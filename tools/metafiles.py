#!/usr/bin/env python3
"""Makes the metafiles the tests of kheru-view draw: each call once or more.

Usage: cd crates/kheru-view/tests/metafiles && python3 -I ../../../../tools/metafiles.py
"""
import struct,math,sys
P=struct.pack
def pad(b): return b+b'\0'*(-len(b)%4)
class E:
    def __init__(s): s.r=[]
    def a(s,k,b=b''): b=pad(b); s.r.append(P('<II',k,8+len(b))+b); return s
    def save(s,fn,w,h,dots=(1920,1080),mm=(508,286)):
        # w,h device units
        fr=(0,0,int(w*mm[0]*100/dots[0]),int(h*mm[1]*100/dots[1]))
        s.a(14,P('<III',0,16,20))
        body=b''.join(s.r); 
        hd=P('<4i4i',0,0,w-1,h-1,*fr)+b' EMF'+P('<IIIHHIII',0x10000,108+len(body),len(s.r)+1,20,0,0,0,0)+P('<ii',*dots)+P('<ii',*mm)+P('<III',0,0,0)+P('<ii',mm[0]*1000,mm[1]*1000)
        open(fn,'wb').write(P('<II',1,8+len(hd))+hd+body)
def rgb(h): return int(h[4:6]+h[2:4]+h[0:2],16)
def dib(w,h,f):
    rows=b''.join(b''.join(bytes(f(x,y)[::-1])+b'\0' for x in range(w)) for y in reversed(range(h)))
    return P('<IiiHHIIiiII',40,w,h,1,32,0,len(rows),0,0,0,0),rows
B=(0,0,0,0)
def pts(l): return b''.join(P('<hh',*p) for p in l)
e=E()
def brush(i,c,st=0,ha=0): e.a(39,P('<IIII',i,st,rgb(c),ha)); e.a(37,P('<I',i))
def pen(i,c,w,st=0): e.a(38,P('<IIiiI',i,st,w,0,rgb(c))); e.a(37,P('<I',i))
def font(i,h,name,esc=0,we=400,it=0): e.a(82,P('<Iiiiii',i,h,0,esc,esc,we)+bytes([it,0,0,0,0,0,0,0])+(name.encode('utf-16le')+b'\0'*64)[:64]+b'\0'*(320-92+12)); e.a(37,P('<I',i))
def text(x,y,t,dx=None,opt=0,rc=B):
    n=len(t); tb=pad(t.encode('utf-16le')); 
    off=76; od=off+len(tb) if dx else 0
    e.a(84,P('<4iIff',0,0,0,0,1,1.,1.)+P('<iiIII4iI',x,y,n,off,opt,*rc,od)+tb+(b''.join(P('<i',v) for v in dx) if dx else b''))
e.a(17,P('<I',1)); e.a(18,P('<I',1))
brush(1,'3070c0'); pen(2,'203040',3)
e.a(43,P('<4i',10,10,110,70)); e.a(44,P('<4iii',130,10,230,70,30,30)); e.a(42,P('<4i',250,10,350,70))
pen(3,'c03030',2,1)
e.a(45,P('<4i4i',370,10,470,70,470,40,420,10)); e.a(46,P('<4i4i',490,10,590,70,590,40,540,10)); e.a(47,P('<4i4i',610,10,710,70,710,40,660,10))
pen(4,'208040',4)
brush(5,'f0a020')
e.a(86,P('<4iI',*B,5)+pts([(60,90),(110,130),(90,180),(30,180),(10,130)]))
e.a(87,P('<4iI',*B,4)+pts([(130,180),(160,90),(190,180),(230,90)]))
e.a(85,P('<4iI',*B,4)+pts([(250,180),(270,60),(330,210),(350,100)]))
e.a(91,P('<4iII',*B,2,8)+P('<II',4,4)+pts([(370,90),(470,90),(470,180),(370,180),(395,110),(445,110),(445,160),(395,160)]))
for i in range(6):
    brush(6+i,'a03060',2,i); e.a(37,P('<I',0x80000008)); e.a(43,P('<4i',490+i*40,90,525+i*40,180))
# path with clip and gradient
e.a(33); e.a(59); e.a(42,P('<4i',10,200,130,320)); e.a(60); e.a(67,P('<I',1))
v=[(10,200,0x20,0x60,0xc0),(130,320,0xf0,0xa0,0x20)]
e.a(118,P('<4iIII',*B,2,1,0)+b''.join(P('<ii4H',x,y,r<<8,g<<8,b<<8,0) for x,y,r,g,b in v)+P('<II',0,1)); e.a(34,P('<i',-1))
v=[(150,320,255,0,0),(210,200,0,255,0),(270,320,0,0,255)]
e.a(118,P('<4iIII',*B,3,1,2)+b''.join(P('<ii4H',x,y,r<<8,g<<8,b<<8,0) for x,y,r,g,b in v)+P('<III',0,1,2))
# bitmap
h,b=dib(8,8,lambda x,y:(x*32,y*32,128) if x>0 or y>0 else (255,0,0))
e.a(81,P('<4iiiiiiiIIIIIIii',*B,290,200,0,0,8,8,80,40,120,len(b),0,0xCC0020,120,120)+h+b)
e.a(81,P('<4iiiiiiiIIIIIIii',*B,430,200,0,0,4,4,80,40,120,len(b),0,0xCC0020,60,60)+h+b)
# masks and / paint
hm,bm=dib(16,16,lambda x,y:(0,0,0) if (x-8)**2+(y-8)**2<50 else (255,255,255))
hp,bp=dib(16,16,lambda x,y:(240,60,60) if (x-8)**2+(y-8)**2<50 else (0,0,0))
brush(20,'80c0f0'); e.a(37,P('<I',0x80000008)); e.a(43,P('<4i',510,200,630,320))
for H,BB,rop in ((hm,bm,0x8800C6),(hp,bp,0xEE0086)):
    e.a(81,P('<4iiiiiiiIIIIIIii',*B,520,210,0,0,16,16,80,40,120,len(BB),0,rop,100,100)+H+BB)
# world rotation
e.a(33); c,s=math.cos(.4),math.sin(.4); e.a(35,P('<6f',c,s,-s,c,690,200)); pen(21,'804020',2); e.a(43,P('<4i',0,0,60,60)); 
font(22,-16,'Arial'); e.a(24,P('<I',rgb('202020'))); text(5,20,'Dreh'); e.a(34,P('<i',-1))
# text
font(23,-28,'Georgia'); e.a(24,P('<I',rgb('303060'))); text(10,340,'Georgia Größe 28')
font(24,-20,'Arial',0,700,1); e.a(22,P('<I',24)); text(300,370,'Grundlinie fett kursiv'); 
e.a(22,P('<I',6)); text(640,340,'Mitte'); e.a(22,P('<I',2)); text(720,370,'rechts')
e.a(22,P('<I',0)); font(25,-18,'Arial',300); text(20,470,'Schräg 30 Grad')
font(26,-18,'Arial'); text(200,420,'gesperrt',[20]*8)
e.a(18,P('<I',2)); e.a(25,P('<I',rgb('ffe080'))); text(200,450,'hinterlegt'); e.a(18,P('<I',1))
font(27,30,'Times New Roman'); text(330,420,'Zellhöhe 30'); 
# xor + region clip
e.a(33); rg=P('<IIII4i',32,1,2,32,480,420,600,480)+P('<8i',480,420,530,480,560,420,600,480)
e.a(75,P('<II',len(rg),5)+rg); brush(28,'20a0a0'); e.a(43,P('<4i',470,410,620,490)); e.a(34,P('<i',-1))
brush(29,'ff0000'); e.a(37,P('<I',0x80000008)); e.a(43,P('<4i',630,420,690,480)); e.a(20,P('<I',7)); brush(30,'ffff00'); e.a(37,P('<I',0x80000008)); e.a(43,P('<4i',660,440,720,490)); e.a(20,P('<I',13))
e.save('own.emf',740,500)
# EMF in LOMETRIC with y up
e=E(); e.a(17,P('<I',2)); e.a(12,P('<ii',0,300)); brush(1,'60a040'); pen(2,'202020',10); e.a(43,P('<4i',100,100,700,500)); e.a(47,P('<4i4i',100,100,700,500,700,300,400,500))
e.a(18,P('<I',1)); font(3,-80,'Arial'); text(120,700,'Oben ist oben'); e.save('lomet.emf',400,300)
# EMF+ only
e=E(); rec=[]
def r(k,f,b=b''): b=pad(b); rec.append(P('<HHII',k,f,12+len(b),len(b))+b)
V=0xDBC01002
r(0x4001,0,P('<IIII',V,1,96,96))
def obj(i,t,b): r(0x4008,t<<8|i,b)
def pl(c): return P('<III',V,0,c)
r(0x400A,0x8000,P('<II',0xFF3070C0,1)+P('<4f',10,10,100,60))
r(0x400E,0x8000,P('<I',0x8040A060)+P('<4f',80,20,120,80))
obj(0,2,P('<IIIIf',V,0,0x2E,0,5.)+P('<iiii',2,2,2,1)+pl(0xFFC03030)) # caps round join round, dash
r(0x400F,0,P('<4f',220,10,100,60))
obj(1,2,P('<IIIIf',V,0,0,0,3.)+pl(0xFF203040))
obj(2,3,P('<III',V,7,0)+P('<14f',340,70,360,10,420,10,440,70,440,90,340,90,340,90)+bytes([0,3,3,3,1,1,0x81]))
obj(3,1,P('<III',V,4,2|4)+P('<I',0)+P('<4f',340,0,100,90)+P('<IIII',0xFFFF0000,0xFF0000FF,0,0)+P('<6f',1,0,0,1,0,0)+P('<I',3)+P('<3f',0,.5,1)+P('<3I',0xFF2060C0,0xFFFFFFFF,0xFFF0A020))
r(0x4014,2,P('<I',3)); r(0x4015,2,P('<I',1))
r(0x4010,0x8000,P('<I',0xFFF0A020)+P('<ff',-90,120)+P('<4f',460,10,90,90)); r(0x4012,1,P('<ff',30,200)+P('<4f',460,10,90,90))
obj(4,3,P('<III',V,13,0)+P('<26f',*[c for k in range(13) for c in (610+45*math.cos(k*math.pi/6),55+45*math.sin(k*math.pi/6))])+bytes([0]+[1]*11+[0x81]))
pb=P('<III',V,13,0)+P('<26f',*[c for k in range(13) for c in (610+45*math.cos(k*math.pi/6),55+45*math.sin(k*math.pi/6))])+bytes([0]+[1]*11+[0x81]); pb=pad(pb)
obj(5,1,P('<IIII',V,3,1,0)+P('<I',0xFFFFFFFF)+P('<ff',610,55)+P('<II',1,0xFF8040C0)+P('<I',len(pb))+pb)
r(0x4014,4,P('<I',5))
obj(6,6,P('<IfIiII',V,24.,2,0,0,7)+'Georgia'.encode('utf-16le'))
obj(7,7,P('<IIIII',V,0,0,1,1)+P('<IIffffIII',0,0,0,0,0,0,0,0,0)+b'\0'*12)
t='Text in der Mitte, umbrochen'
r(0x401C,0x8006,P('<III',0xFF203060,7,len(t))+P('<4f',10,120,220,90)+t.encode('utf-16le'))
r(0x4025,0,P('<I',1)); r(0x402D,0,P('<ff',300,150)); r(0x402F,0,P('<f',20)); r(0x402E,0,P('<ff',1.5,1)); r(0x400B,1,P('<I',1)+P('<4f',-30,-30,60,60)); r(0x4032,0,P('<4f',-20,-20,40,40)); r(0x4009,0,P('<I',0xFF60C0A0)); r(0x4026,0,P('<I',1))
r(0x4018,1,P('<fIII',.5,0,4,5)+P('<10f',400,200,430,130,460,200,490,130,520,200))
import zlib
def png(w,h,f):
    raw=b''.join(b'\0'+b''.join(bytes(f(x,y)) for x in range(w)) for y in range(h))
    ch=lambda t,d:P('>I',len(d))+t+d+P('>I',zlib.crc32(t+d))
    return b'\x89PNG\r\n\x1a\n'+ch(b'IHDR',P('>IIBBBBB',w,h,8,6,0,0,0))+ch(b'IDAT',zlib.compress(raw))+ch(b'IEND',b'')
im=png(32,32,lambda x,y:(x*8,y*8,100,255 if (x-16)**2+(y-16)**2<250 else 0))
obj(8,5,P('<II',V,1)+P('<iiiII',0,0,0,0,1)+im)
r(0x401A,8,P('<Ii',0,2)+P('<4f',0,0,32,32)+P('<4f',560,120,80,80))
obj(9,1,P('<IIIII',V,1,23,0xFF203060,0xFFFFFFFF)); r(0x400A,0,P('<II',9,1)+P('<4f',660,120,60,80))
t='Treiber'; r(0x4036,0x8006,P('<IIII',0xFFC03030,1|4,0,len(t))+pad(t.encode('utf-16le'))+P('<ff',20,250))
r(0x4002,0)
for i in range(0,len(rec)):
    b=b'EMF+'+rec[i]; e.a(70,P('<I',len(b))+b)
e.save('plus.emf',740,270)
# WMF
rw=[]
def w(k,*a,b=b''):
    d=b''.join(P('<h',v) for v in a)+b; d+=b'\0'*(len(d)%2); rw.append(P('<IH',3+len(d)//2,k)+d)
def C(h): return P('<I',rgb(h))
w(0x103,8); w(0x20B,0,0); w(0x20C,500,740); w(0x102,1)
w(0x2FC,b=P('<H',0)+C('3070c0')+P('<H',0)); w(0x12D,0)
w(0x2FA,b=P('<Hhh',0,3,0)+C('203040')); w(0x12D,1)
w(0x41B,70,110,10,10); w(0x61C,30,30,70,230,10,130); w(0x418,70,350,10,250)
w(0x817,10,420,40,470,70,470,10,370); w(0x830,10,540,40,590,70,590,10,490); w(0x81A,10,660,40,710,70,710,10,610)
w(0x324,5,60,90,110,130,90,180,30,180,10,130); w(0x325,4,130,180,160,90,190,180,230,90)
w(0x538,2,4,4,370,90,470,90,470,180,370,180,395,110,445,110,445,160,395,160)
w(0x2FC,b=P('<H',2)+C('a03060')+P('<H',5)); w(0x12D,2); w(0x41B,180,580,90,490)
H,BB=dib(8,8,lambda x,y:(x*32,y*32,128) if x>0 or y>0 else (255,0,0))
w(0xF43,b=P('<I',0xCC0020)+P('<9h',0,8,8,0,0,120,120,200,290)+H+BB)
def wf(h,name,esc=0,we=400,it=0,cs=0): w(0x2FB,h,0,esc,esc,we,b=bytes([it,0,0,cs,0,0,0,0])+(name.encode()+b'\0'*32)[:32])
w(0x209,b=C('303060')); wf(-28,'Georgia'); w(0x12D,3); t='Georgia Größe 28'.encode('cp1252'); w(0x521,len(t),b=t+b'\0'*(len(t)%2)+P('<hh',340,10))
wf(-18,'Arial',300); w(0x12D,4); t=b'Schraeg 30'; w(0x521,len(t),b=t+P('<hh',470,20))
wf(-18,'Arial',0,700,0,204); w(0x12D,5); t='Привет'.encode('cp1251'); w(0xA32,420,200,len(t),0,b=t+b''.join(P('<h',16) for _ in t))
w(0x1E); w(0x416,320,130,200,10); w(0x2FC,b=P('<H',0)+C('20a0a0')+P('<H',0)); w(0x12D,6); w(0x418,340,150,190,-10); w(0x127,-1)
w(0x20C,-500,740); w(0x20B,500,0); w(0x41B,80,600,40,440) # flipped y
w(0)
body=b''.join(rw); hd=P('<HHHIHIH',1,9,0x300,9+len(body)//2,8,max(len(x) for x in rw)//2,0)
open('own.wmf','wb').write(hd+body)
