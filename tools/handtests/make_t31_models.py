"""Hand-test models for test 31 (Unmirror): a ball whose halves share one texture mirrored, two rings (one the mirror
image of the other) sharing one texture, three cubes sharing one texture. Written as OBJ + MTL + PNG into OUT_DIR.
Usage: python -E -P tools/handtests/make_t31_models.py OUT_DIR   (needs Pillow)."""
import math
import os
import sys

from PIL import Image, ImageDraw, ImageFont

OUT = sys.argv[1]


def font(size):
    for name in ('arialbd.ttf', 'arial.ttf', 'DejaVuSans-Bold.ttf'):
        try:
            return ImageFont.truetype(name, size)
        except OSError:
            pass
    return ImageFont.load_default(size)


def grid(draw, side, cells, colour):
    for i in range(cells + 1):
        x = round(i * (side - 1) / cells)
        draw.line([(x, 0), (x, side)], fill=colour, width=2)
        draw.line([(0, x), (side, x)], fill=colour, width=2)


def arrow(draw, x0, y, x1, colour, width=18):
    draw.line([(x0, y), (x1 - width * 2, y)], fill=colour, width=width)
    draw.polygon([(x1, y), (x1 - width * 3, y - width * 2), (x1 - width * 3, y + width * 2)], fill=colour)


def write_obj(name, material, v, vt, vn, faces):
    """faces: list of ((vi, ti, ni), (vi, ti, ni), (vi, ti, ni)) with 0-based indices."""
    with open(os.path.join(OUT, name + '.obj'), 'w', newline='\n') as f:
        f.write('# Wrapped Texture Editor hand test 31 (Unmirror)\n')
        f.write(f'mtllib {name}.mtl\n')
        for p in v:
            f.write('v {:.6f} {:.6f} {:.6f}\n'.format(*p))
        for t in vt:
            f.write('vt {:.6f} {:.6f}\n'.format(*t))
        for n in vn:
            f.write('vn {:.6f} {:.6f} {:.6f}\n'.format(*n))
        f.write(f'o {material}\nusemtl {material}\n')
        for face in faces:
            f.write('f ' + ' '.join(f'{a + 1}/{b + 1}/{c + 1}' for a, b, c in face) + '\n')
    with open(os.path.join(OUT, name + '.mtl'), 'w', newline='\n') as f:
        f.write(f'# Wrapped Texture Editor hand test 31 (Unmirror)\nnewmtl {material}\nKd 1 1 1\nd 1\nmap_Kd {TEXTURE[name]}\n')


# Short texture names: the app names a texture set after its texture file.
TEXTURE = {'t31_mirrored_ball': 't31_ball.png', 't31_two_rings': 't31_rings.png', 't31_repeated_cubes': 't31_cubes.png'}


# --- 1. Ball, u folded at the back and front: the left half and the right half use the same texture, mirrored.
def ball():
    seg, rings = 48, 24
    v, vn, vt, faces = [], [], [], []
    index = {}
    for j in range(rings + 1):
        lat = math.pi * j / rings
        for i in range(seg + 1):
            lon = 2 * math.pi * i / seg
            p = (math.sin(lat) * math.cos(lon), math.cos(lat), math.sin(lat) * math.sin(lon))
            index[(i, j)] = len(v)
            v.append(p)
            vn.append(p)
            u_raw = i / seg
            vt.append((2 * min(u_raw, 1 - u_raw), 1 - j / rings))
    for j in range(rings):
        for i in range(seg):
            a, b, c, d = index[(i, j)], index[(i + 1, j)], index[(i + 1, j + 1)], index[(i, j + 1)]
            if j > 0:
                faces.append(((a, a, a), (b, b, b), (c, c, c)))
            if j < rings - 1:
                faces.append(((a, a, a), (c, c, c), (d, d, d)))
    # Make the outside face outwards: check the first face's winding against its position.
    write_obj('t31_mirrored_ball', 'Ball', v, vt, vn, fix_winding(v, faces))
    side = 1024
    img = Image.new('RGB', (side, side), (236, 232, 222))
    d = ImageDraw.Draw(img)
    grid(d, side, 8, (190, 186, 176))
    big = font(230)
    d.text((140, 250), 'WTE', font=big, fill=(30, 70, 160))
    arrow(d, 120, 700, 900, (200, 40, 40))
    d.text((60, 820), 'this way ->', font=font(90), fill=(40, 120, 60))
    img.save(os.path.join(OUT, 't31_ball.png'))


def fix_winding(v, faces):
    """Every triangle with its normal pointing away from the model's centre (closed convex parts only)."""
    out = []
    for face in faces:
        p = [v[k[0]] for k in face]
        e1 = [p[1][i] - p[0][i] for i in range(3)]
        e2 = [p[2][i] - p[0][i] for i in range(3)]
        n = (e1[1] * e2[2] - e1[2] * e2[1], e1[2] * e2[0] - e1[0] * e2[2], e1[0] * e2[1] - e1[1] * e2[0])
        c = [sum(q[i] for q in p) / 3 for i in range(3)]
        out.append(face if sum(n[i] * c[i] for i in range(3)) >= 0 else (face[0], face[2], face[1]))
    return out


# --- 2. Two rings: the right one is the mirror image of the left one, same UVs (one texture drawn once).
def rings():
    big_r, small_r, seg, sides, gap = 1.0, 0.32, 64, 20, 1.6
    v, vn, vt, faces = [], [], [], []
    for j in range(sides + 1):
        for i in range(seg + 1):
            vt.append((i / seg, j / sides))
    for mirror in (False, True):
        base = len(v)
        for j in range(sides + 1):
            b = 2 * math.pi * j / sides
            for i in range(seg + 1):
                a = 2 * math.pi * i / seg
                n = (math.cos(b) * math.cos(a), math.sin(b), math.cos(b) * math.sin(a))
                p = ((big_r + small_r * math.cos(b)) * math.cos(a), small_r * math.sin(b), (big_r + small_r * math.cos(b)) * math.sin(a))
                if mirror:
                    p, n = (-p[0] + gap, p[1], p[2]), (-n[0], n[1], n[2])
                else:
                    p = (p[0] - gap, p[1], p[2])
                v.append(p)
                vn.append(n)
        for j in range(sides):
            for i in range(seg):
                k = [j * (seg + 1) + i, j * (seg + 1) + i + 1, (j + 1) * (seg + 1) + i + 1, (j + 1) * (seg + 1) + i]
                tri = [((base + a, a, base + a), (base + b, b, base + b), (base + c, c, base + c)) for a, b, c in ((k[0], k[2], k[1]), (k[0], k[3], k[2]))]
                for face in tri:
                    # Outward: the face normal agrees with the vertex normals.
                    p = [v[x[0]] for x in face]
                    e1 = [p[1][q] - p[0][q] for q in range(3)]
                    e2 = [p[2][q] - p[0][q] for q in range(3)]
                    fn = (e1[1] * e2[2] - e1[2] * e2[1], e1[2] * e2[0] - e1[0] * e2[2], e1[0] * e2[1] - e1[1] * e2[0])
                    nn = vn[face[0][0]]
                    faces.append(face if sum(fn[q] * nn[q] for q in range(3)) >= 0 else (face[0], face[2], face[1]))
    write_obj('t31_two_rings', 'Ring', v, vt, vn, faces)
    w, h = 2048, 512
    img = Image.new('RGB', (w, h), (232, 228, 236))
    d = ImageDraw.Draw(img)
    for i in range(17):
        x = round(i * (w - 1) / 16)
        d.line([(x, 0), (x, h)], fill=(186, 180, 196), width=2)
    for i in range(5):
        y = round(i * (h - 1) / 4)
        d.line([(0, y), (w, y)], fill=(186, 180, 196), width=2)
    d.text((80, 150), 'RING  ->  RING  ->', font=font(170), fill=(120, 40, 120))
    img.save(os.path.join(OUT, 't31_rings.png'))


# --- 3. Three cubes in a row, every cube using the same 3 x 2 atlas (faces numbered 1-6).
def cubes():
    v, vn, vt, faces = [], [], [], []
    face_dirs = [((1, 0, 0), (0, 0, -1), (0, 1, 0)), ((-1, 0, 0), (0, 0, 1), (0, 1, 0)), ((0, 1, 0), (1, 0, 0), (0, 0, -1)),
                 ((0, -1, 0), (1, 0, 0), (0, 0, 1)), ((0, 0, 1), (1, 0, 0), (0, 1, 0)), ((0, 0, -1), (-1, 0, 0), (0, 1, 0))]
    pad = 0.02
    for f in range(6):
        cu, cv = f % 3, f // 3
        u0, u1 = cu / 3 + pad, (cu + 1) / 3 - pad
        v0, v1 = 1 - (cv + 1) / 2 + pad, 1 - cv / 2 - pad
        vt += [(u0, v0), (u1, v0), (u1, v1), (u0, v1)]
    for n, _, _ in face_dirs:
        vn.append(n)
    for cube in range(3):
        cx = (cube - 1) * 1.8
        for f, (n, r, up) in enumerate(face_dirs):
            base = len(v)
            for su, sv in ((-1, -1), (1, -1), (1, 1), (-1, 1)):
                v.append(tuple(cx * (q == 0) + 0.5 * n[q] + 0.5 * su * r[q] + 0.5 * sv * up[q] for q in range(3)))
            t = 4 * f
            faces.append(((base, t, f), (base + 1, t + 1, f), (base + 2, t + 2, f)))
            faces.append(((base, t, f), (base + 2, t + 2, f), (base + 3, t + 3, f)))
    write_obj('t31_repeated_cubes', 'Cube', v, vt, vn, faces)
    w, h = 1536, 1024
    img = Image.new('RGB', (w, h), (226, 234, 228))
    d = ImageDraw.Draw(img)
    colours = [(200, 50, 50), (40, 120, 60), (30, 70, 160), (190, 120, 20), (120, 40, 120), (20, 130, 140)]
    for f in range(6):
        cu, cv = f % 3, f // 3
        x0, y0 = cu * 512, cv * 512
        d.rectangle([x0 + 10, y0 + 10, x0 + 501, y0 + 501], outline=(150, 160, 152), width=6)
        d.text((x0 + 170, y0 + 90), str(f + 1), font=font(300), fill=colours[f])
    img.save(os.path.join(OUT, 't31_cubes.png'))


ball()
rings()
cubes()
print('written to', OUT)
