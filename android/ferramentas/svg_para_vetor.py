"""Converte os SVGs simples do kit (silli/marca) em VectorDrawable do Android.

Uso: python svg_para_vetor.py <svg> <xml de saída> <largura em dp>
Só entende o que o kit usa: <path fill d transform="translate(x y) scale(s)"> e viewBox com deslocamento.
"""
import re
import sys
import xml.etree.ElementTree as ET
from pathlib import Path

svg, saida, largura = Path(sys.argv[1]), Path(sys.argv[2]), float(sys.argv[3])
raiz = ET.parse(svg).getroot()
vx, vy, vw, vh = map(float, raiz.get("viewBox").split())
altura = largura * vh / vw
linhas = [
    '<?xml version="1.0" encoding="utf-8"?>',
    f"<!-- Gerado de silli/marca/{svg.name} por android/ferramentas/svg_para_vetor.py: não editar à mão. -->",
    '<vector xmlns:android="http://schemas.android.com/apk/res/android"',
    f'    android:width="{largura:g}dp"',
    f'    android:height="{altura:g}dp"',
    f'    android:viewportWidth="{vw:g}"',
    f'    android:viewportHeight="{vh:g}">',
    f'    <group android:translateX="{-vx:g}" android:translateY="{-vy:g}">',
]
for p in raiz.iter("{http://www.w3.org/2000/svg}path"):
    cor = p.get("fill", "#000000")
    d = " ".join(p.get("d").split())
    t = p.get("transform", "")
    tx = ty = 0.0
    s = 1.0
    if m := re.search(r"translate\(([-\d.]+)[ ,]+([-\d.]+)\)", t):
        tx, ty = float(m[1]), float(m[2])
    if m := re.search(r"scale\(([-\d.]+)\)", t):
        s = float(m[1])
    abre = f'        <group android:translateX="{tx:g}" android:translateY="{ty:g}" android:scaleX="{s:g}" android:scaleY="{s:g}">'
    linhas += [abre, f'            <path android:fillColor="{cor}" android:pathData="{d}" />', "        </group>"]
linhas += ["    </group>", "</vector>", ""]
saida.write_text("\n".join(linhas), encoding="utf-8")
print(saida.name, f"{largura:g}x{altura:g}dp")
