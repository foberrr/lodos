"""Aura sahnelerinin çizim malzemeleri. Hepsi burada kodla üretilir; hazır görsel kullanılmaz.
Çıktı: ui/sahne/*.png, *.jpg   Çalıştırma: python3 araclar/cizimler.py"""
import io, math, random
import numpy as np
from PIL import Image, ImageDraw, ImageFont, ImageFilter, ImageChops
from scipy.ndimage import gaussian_filter, zoom, map_coordinates
import cairosvg
OUT='ui/sahne/'; FN='ui/fonts/'
FONTS=[FN+'Anton-Regular.ttf',FN+'RubikDirt.ttf',FN+'Bitter-Black.ttf',FN+'Montserrat-ExtraBold.ttf']

def noise(w,h,cell,rng):
    g=rng.random((h//cell+3,w//cell+3)); z=zoom(g,cell,order=1)[:h,:w]; return z
def fbm(w,h,rng,cells=(160,60,22,8),amps=(.5,.28,.15,.07)):
    return sum(a*noise(w,h,c,rng) for c,a in zip(cells,amps))
def crumple(w,h,rng,n=46):
    """Buruşuk kâğıt: rastgele kırışık çizgileri, bir yanı ışık bir yanı gölge"""
    y,x=np.mgrid[0:h,0:w].astype(np.float32); o=np.zeros((h,w),np.float32)
    for _ in range(n):
        a=rng.random()*math.pi; cx,cy=rng.random()*w,rng.random()*h; L=(.15+rng.random()*.5)*w
        d=(x-cx)*math.sin(a)-(y-cy)*math.cos(a); t=(x-cx)*math.cos(a)+(y-cy)*math.sin(a)
        d=d+8*np.sin(t/37+rng.random()*6); f=np.exp(-(t/L)**4); s=14+rng.random()*46
        o+=f*np.sign(d)*np.exp(-np.abs(d)/s)*(.25+rng.random()*.6)
    return gaussian_filter(o,.8)

def svg(body,w=256,h=256,vb='0 0 256 256'):
    b=cairosvg.svg2png(bytestring=f'<svg xmlns="http://www.w3.org/2000/svg" viewBox="{vb}" fill="none" stroke="#fff" stroke-width="13" stroke-linecap="round" stroke-linejoin="round">{body}</svg>'.encode(),output_width=w,output_height=h)
    return Image.open(io.BytesIO(b)).getchannel('A')
def star(n,r1,r2,cx=128,cy=128,rot=0):
    p=[(cx+(r1 if i%2==0 else r2)*math.sin(rot+i*math.pi/n),cy-(r1 if i%2==0 else r2)*math.cos(rot+i*math.pi/n)) for i in range(2*n)]
    return 'M'+' L'.join(f'{a:.0f} {b:.0f}' for a,b in p)+'Z'
FILL='fill="#fff" stroke="none"'
STICK={
 'simsek':f'<path d="M150 8 L58 142 L120 138 L96 248 L204 100 L138 104 Z" {FILL}/>',
 'yildiz':f'<path d="{star(5,120,50)}" {FILL}/>',
 'patla':f'<path d="{star(9,124,54,rot=.2)}" {FILL}/>',
 'carpi':'<path d="M48 40 C96 90 160 158 214 214 M210 34 C150 92 104 150 40 222" stroke-width="30"/>',
 'halka':'<path d="M210 70 C160 14 60 30 34 110 C14 190 90 244 166 222 C236 200 250 120 200 62" stroke-width="17"/>',
 'ok':'<path d="M22 190 C70 90 140 70 218 84 M168 36 L226 84 L176 140" stroke-width="20"/>',
 'alev':f'<path d="M128 248 C48 248 26 184 58 128 C64 156 78 160 84 146 C72 96 104 60 134 12 C130 60 170 78 174 116 C184 108 186 96 184 84 C226 128 232 248 128 248 Z" {FILL}/>',
 'igne':'<path d="M40 196 L204 60 C224 44 244 66 226 84 L62 220 C38 238 14 212 34 192 C50 178 72 198 56 214" stroke-width="10"/><path d="M206 46 L236 80" stroke-width="22"/>',
 'dalga':'<path d="M14 92 C54 36 82 36 122 92 S192 148 242 92 M14 164 C54 108 82 108 122 164 S192 220 242 164" stroke-width="22"/>',
 'hedef':'<circle cx="128" cy="128" r="18" fill="#fff"/><circle cx="128" cy="128" r="46"/><circle cx="128" cy="128" r="78"/><circle cx="128" cy="128" r="110"/>',
 'goz':'<path d="M14 128 C66 50 190 50 242 128 C190 206 66 206 14 128 Z"/><circle cx="128" cy="128" r="36" fill="#fff"/><path d="M60 62 L44 36 M104 44 L98 14 M152 44 L158 14 M196 62 L212 36"/>',
 # Punk Poyraz: ibikli martı başı
 'poyraz':f'<path d="M84 96 L62 26 L104 70 L108 8 L138 64 L162 10 L168 70 L208 36 L186 98 Z" {FILL}/><path d="M66 128 C66 88 104 72 140 78 C176 84 190 106 190 128 L246 150 C226 166 204 168 184 162 C176 196 150 214 140 246 L70 246 C82 214 66 170 66 128 Z"/><circle cx="148" cy="122" r="11" fill="#fff"/><path d="M124 100 L172 108 M96 178 L112 214 M116 176 L128 206"/>',
}
def stickers():
    for k,b in STICK.items(): svg(b).save(OUT+k+'.png',optimize=True)

def torn(w,h,poly,rng,rough=9):
    """Çokgenin yırtık kenarlı maskesi"""
    S=Image.new('L',(w,h)); ImageDraw.Draw(S).polygon(poly,fill=255)
    n1,n2=fbm(w,h,rng,(38,15,6),(.55,.3,.15))-.5,fbm(w,h,rng,(38,15,6),(.55,.3,.15))-.5
    y,x=np.mgrid[0:h,0:w]
    m=map_coordinates(np.asarray(S,np.float32),[y+n1*rough*4,x+n2*rough*4],order=1,mode='constant')
    return np.clip((m-90)/70,0,1)

WORDS=['LODOS','SES AÇ','GÜRÜLTÜ','DALGA','FIRTINA','BU GECE','KIYIDAN UZAK','RÜZGÂR VAR','DURMA','ÇATI KATI','POYRAZ','DEVAM','YÜKSEK SES']
def word_img(t,px,rng,font=None):
    f=ImageFont.truetype(font or rng.choice(FONTS),px); b=f.getbbox(t); im=Image.new('L',(b[2]-b[0]+20,b[3]-b[1]+20)); ImageDraw.Draw(im).text((10-b[0],10-b[1]),t,font=f,fill=255); return im
def splat(w,h,cx,cy,r,rng):
    im=Image.new('L',(w,h)); d=ImageDraw.Draw(im)
    for _ in range(int(60+r)):
        a=rng.random()*2*math.pi; q=abs(rng.normal())*r; s=max(.7,r*.13*rng.random()**3*6*math.exp(-q/r)); x,y=cx+math.cos(a)*q,cy+math.sin(a)*q; d.ellipse([x-s,y-s,x+s,y+s],fill=255)
    return np.asarray(im,np.float32)/255
def spray(w,h,pts,r,rng,drip=True):
    im=Image.new('L',(w,h)); d=ImageDraw.Draw(im)
    for (x0,y0),(x1,y1) in zip(pts,pts[1:]):
        n=int(math.hypot(x1-x0,y1-y0)/3)+1
        for i in range(n+1):
            x,y=x0+(x1-x0)*i/n,y0+(y1-y0)*i/n; d.ellipse([x-r,y-r,x+r,y+r],fill=255)
    if drip:
        for _ in range(3):
            x,y=pts[rng.integers(len(pts))]; L=40+rng.random()*110; d.line([x,y,x,y+L],fill=255,width=int(r*.5)+1); d.ellipse([x-r*.4,y+L-r*.4,x+r*.4,y+L+r*.4],fill=255)
    a=gaussian_filter(np.asarray(im,np.float32)/255,r*.28); halo=gaussian_filter(a,r*.9)
    return np.clip(a*1.15+(rng.random((h,w))<halo*.5)*.8*halo**.3,0,1)

def punk(seed,W=1600,H=900):
    """Kolaj. Kanallar: R gri, G birinci renk, B ikinci renk; renkler programda verilir."""
    rng=np.random.default_rng(seed); g=np.full((H,W),.10,np.float32)+crumple(W,H,rng)*.10; c1=np.zeros((H,W),np.float32); c2=c1.copy()
    def put(mask,val,ca=0,cb=0,alpha=1):
        nonlocal g,c1,c2
        m=mask*alpha; g=g*(1-m)+val*m; c1=c1*(1-m)+ca*m; c2=c2*(1-m)+cb*m
    yy,xx=np.mgrid[0:H,0:W].astype(np.float32)
    dots=lambda cell,cov:np.clip(((cov*.62)-np.hypot(((xx+yy)/cell/1.414)%1-.5,((xx-yy)/cell/1.414)%1-.5))*7+.5,0,1)
    spots=[]
    for i in range(30):
        # Kenarlar kalabalık, orta sakin: sözler ortada duracak
        a=i/30*2*math.pi+rng.random()*.5; k=.62+rng.random()*.5
        spots.append((W/2+math.cos(a)*W*.52*k,H/2+math.sin(a)*H*.56*k))
    rng.shuffle(spots)
    for i,(cx,cy) in enumerate(spots):
        w2,h2=W*(.07+rng.random()*.10),H*(.10+rng.random()*.15); rot=(rng.random()-.5)*.7
        n=rng.integers(4,7); poly=[]
        for j in range(n):
            t=j/n*2*math.pi+math.pi/4+(rng.random()-.5)*.45; x,y=math.cos(t)*w2*1.35,math.sin(t)*h2*1.35
            poly.append((cx+x*math.cos(rot)-y*math.sin(rot),cy+x*math.sin(rot)+y*math.cos(rot)))
        m=torn(W,H,poly,rng); rim=np.clip(gaussian_filter(m,5)*3.0-.25*fbm(W,H,rng,(20,8),(.6,.4)),0,1)
        sh=np.roll(np.roll(gaussian_filter(rim,7),9,0),7,1); put(sh,.02,alpha=.75); put(rim,.93-.1*rng.random())
        kind=['krem','nokta','siyah','renk','renk2','halka','serit','gazete','kelime','kelime','cikartma','cikartma'][i%12]
        tex=.86+crumple(W,H,rng,8)*.09+(rng.random((H,W))-.5)*.10
        if kind=='krem': put(m,tex)
        elif kind=='nokta': put(m,tex); put(m*dots(9,np.clip(1.25-np.hypot(xx-cx,yy-cy)/(w2*1.7),0,1)),.06)
        elif kind=='siyah':
            put(m,.08+crumple(W,H,rng,10)*.12)
            for _ in range(5):
                a=rng.random()*3.14; d=np.abs((xx-cx+rng.random()*60-30)*math.sin(a)-(yy-cy)*math.cos(a)); put(m*np.clip(1.6-d,0,1)*(rng.random((H,W))>.35),.8)
        elif kind in('renk','renk2'):
            put(m,.5,ca=kind=='renk',cb=kind=='renk2'); s=splat(W,H,cx+30,cy-20,w2*.7,rng); put(m*s,.05)
            ang=np.arctan2(yy-cy,xx-cx); put(m*((np.sin(ang*14)>.55)&(np.hypot(xx-cx,yy-cy)>w2*.5)),.06)
        elif kind=='halka': put(m,tex); put(m*(np.sin(np.hypot(xx-cx,yy-cy)*.42)>0),.06)
        elif kind=='serit': put(m,tex); put(m*(np.sin((xx*math.cos(rot+.8)+yy*math.sin(rot+.8))*.26)>.1),.07)
        elif kind=='gazete':
            put(m,tex); im=Image.new('L',(W,H)); d=ImageDraw.Draw(im)
            for r in range(int(h2*2.6/9)):
                x=cx-w2*1.1
                while x<cx+w2*1.1: L=5+rng.random()*26; d.rectangle([x,cy-h2*1.2+r*9,x+L,cy-h2*1.2+r*9+4],fill=255); x+=L+5
            put(m*np.asarray(im.rotate(-math.degrees(rot),center=(cx,cy)),np.float32)/255,.15,alpha=.8)
        if kind in('kelime','cikartma','krem'):
            dark=rng.random()<.4
            if kind!='krem': put(m,.07 if dark else tex)
            if kind=='cikartma':
                n=['poyraz','goz','simsek','hedef','yildiz','alev','patla'][rng.integers(7)]; s=int(min(w2,h2)*1.9); im=svg(STICK[n],s,s)
            else:
                t=WORDS[rng.integers(len(WORDS))]; im=word_img(t,int(h2*.95),rng); k=min(1,w2*2.0/im.width); im=im.resize((max(1,int(im.width*k)),max(1,int(im.height*min(1.5,max(k,1))))))
            im=im.rotate(-math.degrees(rot)+rng.normal()*4,expand=True); L=Image.new('L',(W,H)); L.paste(im,(int(cx-im.width/2),int(cy-im.height/2)))
            worn=np.asarray(L,np.float32)/255*(fbm(W,H,rng,(14,5),(.6,.4))>.27)
            col=rng.random(); put(m*worn,.93 if dark else .05,ca=float(col<.25),cb=0)
    # Ortadaki büyük siyah sayfa
    b=[(W*.17,H*.25),(W*.36,H*.17),(W*.62,H*.21),(W*.85,H*.19),(W*.83,H*.52),(W*.87,H*.78),(W*.60,H*.82),(W*.38,H*.78),(W*.15,H*.80),(W*.19,H*.50)]
    m=torn(W,H,b,rng,11); rim=np.clip(gaussian_filter(m,6)*3-.3*fbm(W,H,rng,(20,8),(.6,.4)),0,1)
    put(np.roll(gaussian_filter(rim,14),12,0),.0,alpha=.8); put(rim,.92); put(m,.105+crumple(W,H,rng,60)*.13+(rng.random((H,W))-.5)*.05)
    # Bantlar
    for _ in range(7):
        a=rng.random()*2*math.pi; cx,cy=W/2+math.cos(a)*W*.36,H/2+math.sin(a)*H*.36; r=(rng.random()-.5)*1.2; w2,h2=70+rng.random()*35,20+rng.random()*7
        p=[(-w2,-h2),(w2,-h2),(w2,h2),(-w2,h2)]; p=[(cx+x*math.cos(r)-y*math.sin(r),cy+x*math.sin(r)+y*math.cos(r)) for x,y in p]
        put(torn(W,H,p,rng,2),[.62,.78][rng.integers(2)]+crumple(W,H,rng,6)*.12,alpha=.93)
    # Sprey ve sıçramalar
    for k in range(6):
        a=k/6*2*math.pi+rng.random(); cx,cy=W/2+math.cos(a)*W*.40,H/2+math.sin(a)*H*.38; s=60+rng.random()*70; typ=rng.integers(4)
        pts={0:[(cx-s,cy-s),(cx+s,cy+s)],1:[(cx+s*math.cos(t/9),cy+s*.8*math.sin(t/9)) for t in range(62)],2:[(cx-s*1.6+i*s*.55,cy+(-1)**i*s*.55) for i in range(7)],3:[(cx-s,cy),(cx-s*.2,cy-s),(cx,cy+s*.5),(cx+s,cy-s*.7)]}[int(typ)]
        S=spray(W,H,pts,7+rng.random()*5,rng)
        if typ==0: S=np.maximum(S,spray(W,H,[(cx+s,cy-s),(cx-s,cy+s)],9,rng))
        put(S,.5,ca=float(k%3!=2),cb=float(k%3==2))
    for _ in range(9):
        a=rng.random()*2*math.pi; put(splat(W,H,W/2+math.cos(a)*W*.43,H/2+math.sin(a)*H*.42,22+rng.random()*48,rng),[.04,.93][rng.integers(2)])
    # Fotokopi kiri
    g+= (rng.random((H,W))-.5)*.10; g=np.where(rng.random((H,W))<.004,.85,g); g=np.where(rng.random((H,W))<.004,.03,g)
    im=np.stack([np.clip(g,0,1),np.clip(c1,0,1),np.clip(c2,0,1)],-1); Image.fromarray((im*255).astype(np.uint8)).save(OUT+f'punk{seed}.jpg',quality=80,subsampling=0,optimize=True)

def manga():
    rng=np.random.default_rng(5); N=1100; im=Image.new('L',(N*2,N*2)); d=ImageDraw.Draw(im)
    for i in range(230):
        a=i/230*2*math.pi+rng.normal()*.008; r0=N*(.44+rng.random()*.30); w=.0035+rng.random()*.010; c=N
        d.polygon([(c+math.cos(a)*r0,c+math.sin(a)*r0),(c+math.cos(a-w)*N*1.5,c+math.sin(a-w)*N*1.5),(c+math.cos(a+w)*N*1.5,c+math.sin(a+w)*N*1.5)],fill=255)
    im.resize((N,N),Image.LANCZOS).save(OUT+'hiz.png',optimize=True)
    im=Image.new('L',(1600*2,500*2)); d=ImageDraw.Draw(im)
    for i in range(90):
        y=rng.random()*1000; x=rng.random()*1800-300; L=600+rng.random()*2200; t=2+rng.random()*9; d.polygon([(x,y),(x+L,y-t),(x+L*.96,y),(x+L,y+t)],fill=255)
    im.resize((1600,500),Image.LANCZOS).save(OUT+'cizgi.png',optimize=True)
def city():
    for k in range(2):
        rng=np.random.default_rng(20+k); W,H=1500,520; b=Image.new('L',(W,H)); d=ImageDraw.Draw(b); win=Image.new('L',(W,H)); e=ImageDraw.Draw(win); neon=Image.new('L',(W,H)); f=ImageDraw.Draw(neon); x=0
        while x<W:
            w=int(60+rng.random()*110); h=int(H*(.30+rng.random()*(.62 if k else .45))); x1=min(W,x+w); d.rectangle([x,H-h,x1,H],fill=255); r=rng.random()
            if r<.3: d.rectangle([x+w*.3,H-h-22,x+w*.62,H-h],fill=255); d.line([x+w*.46,H-h-70,x+w*.46,H-h],fill=255,width=3)
            elif r<.5: d.polygon([(x,H-h),(x+w*.5,H-h-34),(x1,H-h)],fill=255)
            for wy in range(H-h+14,H-8,17):
                for wx in range(x+9,x1-12,15):
                    if rng.random()<.34: e.rectangle([wx,wy,wx+7,wy+9],fill=int(110+rng.random()*145))
            if rng.random()<.42 and h>150:
                nx=x+int(w*.5); ny=H-h+30; nh=int(70+rng.random()*70); e.rectangle([nx-20,ny-6,nx+20,ny+nh+6],fill=0); f.rounded_rectangle([nx-15,ny,nx+15,ny+nh],7,outline=255,width=4)
                for q in range(ny+13,ny+nh-8,17): f.line([nx-6,q,nx+6,q+(-1)**q*4],fill=255,width=4)
            x=x1+int(rng.random()*5)
        for n,i in (('bina',b),('pencere',win),('tabela',neon)): i.save(OUT+f'{n}{k}.png',optimize=True)
def trees():
    for k in range(3):
        rng=np.random.default_rng(60+k); W,H=1600,620; im=Image.new('L',(W,H)); d=ImageDraw.Draw(im); n=[34,20,9][k]
        for i in range(n):
            x=(i+rng.random()*.8)/n*W; h=H*[.45,.66,.96][k]*(.62+rng.random()*.38); w=h*(.17+rng.random()*.06); d.rectangle([x-h*.012,H-h*.9,x+h*.012,H],fill=255); lv=int(9+h/60)
            for j in range(lv):
                t=j/lv; y=H-h+h*.93*t; hw=w*(t**.85)+3
                for s in(-1,1):
                    drop=h*.055; p=[(x,y-h*.05)]
                    for q in range(1,6): p.append((x+s*hw*q/5*(.88+rng.random()*.24),y+drop*q/5+rng.random()*6)); p.append((x+s*hw*(q-.45)/5,y+drop*q/5+h*.028+rng.random()*5))
                    p.append((x,y+h*.05)); d.polygon(p,fill=255)
        yy=np.arange(W); gr=[H-26-18*math.sin(v/170+k)-9*math.sin(v/61+k*2) for v in yy]; d.polygon([(0,H)]+list(zip(yy.tolist(),gr))+[(W,H)],fill=255); im.save(OUT+f'agac{k}.png',optimize=True)
def doodles():
    D={'k_yildiz':f'<path d="{star(5,112,46)}"/>','k_kalp':'<path d="M128 226 C30 150 20 90 56 56 C86 30 118 46 128 80 C138 46 170 30 200 56 C236 90 226 150 128 226 Z M70 96 C74 80 84 74 96 74"/>','k_spiral':'<path d="M130 128 C140 108 164 122 158 146 C150 178 100 176 92 138 C84 90 140 60 184 84 C236 114 226 200 164 224 C96 246 28 200 34 128"/>',
     'k_marti':'<path d="M20 120 C60 60 104 74 128 130 C152 74 196 60 236 120"/><path d="M44 196 C64 168 84 172 96 198 C108 172 128 168 148 196"/>','k_nota':'<ellipse cx="78" cy="196" rx="34" ry="25" transform="rotate(-18 78 196)" fill="#fff"/><path d="M110 190 V44 C150 50 184 72 190 118"/>','k_ok':'<path d="M24 60 C40 170 130 200 214 168 M170 124 L222 164 L178 218"/>','k_dalga':'<path d="M10 128 C40 70 70 70 98 128 S158 186 186 128 S230 84 250 110"/>'}
    for k,b in D.items(): svg(b,200,200).save(OUT+k+'.png',optimize=True)
if __name__=='__main__':
    stickers(); [punk(s) for s in (1,2,3)]; manga(); city(); trees(); doodles()
