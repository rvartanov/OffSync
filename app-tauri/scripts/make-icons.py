from PIL import Image, ImageDraw
import math, os
S=2048; sc=S/512
img=Image.new('RGBA',(S,S),(0,0,0,0)); d=ImageDraw.Draw(img)
# tile gradient
for y in range(S):
    t=y/S
    r=int(0x17+(0x00-0x17)*t); g=int(0x2b+(0x6b-0x2b)*t); b=int(0x35+(0x5b-0x35)*t)
    d.line([(0,y),(S,y)],fill=(r,g,b,255))
mask=Image.new('L',(S,S),0); md=ImageDraw.Draw(mask)
md.rounded_rectangle([16*sc,16*sc,496*sc,496*sc],radius=112*sc,fill=255)
img.putalpha(mask); d=ImageDraw.Draw(img)
def arc(cx,cy,r,w,color,a0,a1):
    d.arc([ (cx-r)*sc,(cy-r)*sc,(cx+r)*sc,(cy+r)*sc],start=a0,end=a1,fill=color,width=int(w*sc))
# gradient outer arc segments
for i in range(60):
    t=i/59
    # cyan -> blue -> magenta
    if t<0.55:
        u=t/0.55; c=(int(0x22+(0x25-0x22)*u),int(0xd3+(0x63-0xd3)*u),int(0xee+(0xeb-0xee)*u),255)
    else:
        u=(t-0.55)/0.45; c=(int(0x25+(0xd9-0x25)*u),int(0x63+(0x46-0x63)*u),int(0xeb+(0xef-0xeb)*u),255)
    arc(256,300,160,34,c,180+180*t,180+180*(t+1/59))
arc(256,300,100,26,(0xa3,0xe6,0x35,255),180,360)
d.ellipse([(256-20)*sc,(300-20)*sc,(256+20)*sc,(300+20)*sc],fill=(255,255,255,255))
# sync arcs
arc(256,372,84,24,(255,255,255,255),20,160)
arc(256,372,84,24,(0x73,0xd9,0xbd,255),200,340)
d.polygon([(312*sc,380*sc),(306*sc,420*sc),(268*sc,404*sc)],fill=(255,255,255,255))
d.polygon([(200*sc,364*sc),(206*sc,324*sc),(244*sc,340*sc)],fill=(0x73,0xd9,0xbd,255))
import pathlib
ROOT=pathlib.Path(__file__).resolve().parents[2]
out=str(ROOT/'brand/icons')
os.makedirs(out,exist_ok=True)
for size in [16,32,64,128,180,192,256,512,1024]:
    img.resize((size,size),Image.LANCZOS).save(f'{out}/offsync-{size}.png')
img.resize((512,512),Image.LANCZOS).save(ROOT/'app-tauri/frontend/icon.png')
(ROOT/'app-tauri/src-tauri/icons').mkdir(parents=True,exist_ok=True)
img.resize((512,512),Image.LANCZOS).save(ROOT/'app-tauri/src-tauri/icons/icon.png')
# favicon ico multi-size
img.resize((256,256),Image.LANCZOS).save(f'{out}/offsync-favicon.ico',sizes=[(16,16),(32,32),(48,48),(64,64)])
print('icons klaar')
