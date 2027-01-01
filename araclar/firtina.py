"""Poyraz: Fırtına Sayısı. Listeye özel temanın çizgi roman sayfası; tamamı kodla çizilir.
Çıktı: ui/sahne/firtina.jpg   Çalıştırma: python3 araclar/firtina.py"""
import math
import numpy as np
from PIL import Image, ImageDraw
from scipy.ndimage import gaussian_filter
W,H=1920,1080; rng=np.random.default_rng(7)
NAVY,DEEP,TEAL,MINT,MUST,CORAL,CREAM=[np.array(c,np.float32) for c in((27,30,74),(15,16,44),(17,122,128),(120,205,190),(255,193,69),(255,94,77),(250,238,212))]
yy,xx=np.mgrid[0:H,0:W].astype(np.float32); im=np.zeros((H,W,3),np.float32)+NAVY
def put(m,c,a=1.): global im; m=np.clip(m,0,1)[...,None]*a; im=im*(1-m)+c*m
def dots(cov,cell=13,ang=.5):
    u,v=(xx*math.cos(ang)+yy*math.sin(ang))/cell,(-xx*math.sin(ang)+yy*math.cos(ang))/cell
    return np.clip((np.sqrt(np.clip(cov,0,1)/math.pi)-np.hypot(u%1-.5,v%1-.5))*cell*.9+.5,0,1)*(cov>.015)
def poly(p,blur=.7):
    s=Image.new('L',(W,H)); ImageDraw.Draw(s).polygon(p,fill=255); return gaussian_filter(np.asarray(s,np.float32)/255,blur)
# Gökyüzü: alttan yükselen turkuaz baskı noktaları
put(dots((yy/H)**1.6*.9),TEAL); put(dots(np.clip(.5-np.hypot(xx-W*.2,(yy-H*.12)*1.3)/900,0,1)*1.2,13,.9),CORAL,.85)
# Fener ışığı: iki geniş huzme
lx,ly=W*.845,H*.40
for a,w,c in((math.radians(197),.115,MUST),(math.radians(-14),.13,MUST)):
    d=np.abs((np.arctan2(yy-ly,xx-lx)-a+math.pi)%(2*math.pi)-math.pi); r=np.hypot(xx-lx,yy-ly); put(np.clip((w-d)*r*.6,0,1),c,.20); put(dots(np.clip(1-d/w,0,1)*np.clip(1.15-r/1500,0,1)*.75,11,.2),c,.95)
# Fırtına bulutları: kalın mürekkep çizgili, düz renk
for cx,cy,s,c in((W*.10,H*.02,1.35,DEEP),(W*.42,H*-.03,1.15,DEEP),(W*.72,H*.0,1.0,DEEP),(W*.27,H*.03,.8,NAVY*1.45),(W*.93,H*.03,.9,NAVY*1.45)):
    f=np.full((H,W),9e9,np.float32)
    for k in range(9): f=np.minimum(f,np.hypot(xx-cx-(k-4)*62*s,(yy-cy-26*s*math.sin(k*2.1)))-(58+26*math.sin(k*1.7+cx))*s)
    put(np.clip(7-f,0,1),DEEP*.35); put(np.clip(-f,0,1),c); put(np.clip(-f-10,0,1)*dots(np.clip((yy-cy)/(120*s),0,1)*.5,10,.8),TEAL)
# Şimşekler
for x,y,s in((W*.17,H*.13,1.),(W*.565,H*.10,.78)):
    p=[(0,0),(58,0),(28,86),(82,80),(-18,250),(8,124),(-44,132)]; p=[(x+a*s*1.5,y+b*s*1.5) for a,b in p]; put(gaussian_filter(poly(p),5)*3,DEEP*.3); put(np.roll(poly(p),(5,7),(0,1)),CORAL); put(poly(p),MUST)
# Yağmur çizgileri
s=Image.new('L',(W,H)); d=ImageDraw.Draw(s)
for _ in range(230): x,y,L=rng.random()*W*1.2,rng.random()*H,20+rng.random()*70; d.line([x,y,x-L*.42,y+L],fill=int(90+rng.random()*130),width=int(1+rng.random()*2.6))
put(np.asarray(s,np.float32)/255,MINT,.6)
# Kayalık ve fener
put(poly([(W*.70,H),(W*.75,H*.80),(W*.79,H*.77),(W*.82,H*.715),(W*.875,H*.72),(W*.91,H*.79),(W*.96,H*.80),(W,H*.86),(W,H)]),DEEP*.55)
tw=lambda a,b,y0,y1,c:put(poly([(lx-a,y0),(lx+a,y0),(lx+b,y1),(lx-b,y1)]),c)
tw(43,71,H*.44,H*.74,DEEP*.3); tw(35,62,H*.445,H*.735,CREAM)
for k in range(3): y0,y1=H*(.49+k*.085),H*(.532+k*.085); f=lambda y:35+27*(y-H*.445)/(H*.29); put(poly([(lx-f(y0),y0),(lx+f(y0),y0),(lx+f(y1),y1),(lx-f(y1),y1)]),CORAL)
put(poly([(lx+10,H*.445),(lx+36,H*.445),(lx+63,H*.735),(lx+24,H*.735)])*dots(np.full((H,W),.32),9,.7),DEEP); tw(52,52,H*.425,H*.445,DEEP*.3); tw(30,30,H*.375,H*.425,DEEP*.3); tw(24,24,H*.380,H*.425,MUST); put(poly([(lx-40,H*.377),(lx,H*.33),(lx+40,H*.377)]),CORAL*.8)
# Deniz: üç kat dalga, köpük çizgisi ve baskı noktası
for k,(y,c) in enumerate(((H*.80,TEAL*.75),(H*.865,TEAL*1.05),(H*.93,NAVY*.9))):
    crest=y+30*np.abs(np.sin(xx/(150+k*26)+k*1.3))-34; put(np.clip(yy-crest+6,0,1),DEEP*.3); put(np.clip(yy-crest,0,1),c); put(np.clip(1-np.abs(yy-crest-13)/3.4,0,1),CREAM,.9); put(np.clip(yy-crest-26,0,1)*dots(np.clip((yy-crest)/170,0,1)*.42,11,.35),DEEP)
# Baskı kayması ve kâğıt dokusu
im[...,0]=np.roll(im[...,0],3,1); im[...,2]=np.roll(im[...,2],-2,1); im+=gaussian_filter(rng.normal(size=(H,W)),.7)[...,None]*7
Image.fromarray(np.clip(im,0,255).astype(np.uint8)).save('ui/sahne/firtina.jpg',quality=84,optimize=True)
