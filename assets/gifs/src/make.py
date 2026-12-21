"""Run python -B make.py with Pillow and NumPy. All coordinates are native pixels."""
from pathlib import Path
from math import sin, cos, pi
import numpy as np
from PIL import Image, ImageDraw, ImageFilter

SRC = Path(__file__).resolve().parent
OUT = SRC.parent
colors = "000000 191729 343149 595974 8d99ba c3d6ea eef8ff ffffff 963f52 e87d78 ffa58d ffd1ad 560f36 90163e c72f49 f75a55 c57938 ffc443 fff29b 164584 187ed5 53cdff 51d59c d0b79a".split()
palette = bytes.fromhex(''.join(colors))
T,K,D,G,S,H,W,F,R,A,P,L,B,M,C,V,O,Y,J,N,U,Q,E,Z = range(len(colors))
def canvas(w,h):
    im=Image.new("P",(w,h))
    im.putpalette(palette)
    return im

def stroke(im,c=K):
    alpha=im.point([0]+[255]*255,"L")
    out=canvas(*im.size)
    out.paste(c,(0,0,*im.size),alpha.filter(ImageFilter.MaxFilter(3)))
    out.paste(im,(0,0),alpha)
    return out

def put(im,obj,x=0,y=0):
    im.paste(obj,(int(x),int(y)),obj.point([0]+[255]*255,"L"))

class Pen:
    def __init__(self,im,x=0,y=0,flip=False):
        self.d=ImageDraw.Draw(im)
        self.x,self.y,self.sign=x,y,-1 if flip else 1
    def pts(self,p):
        return [(round(self.x+self.sign*x),round(self.y+y)) for x,y in zip(p[::2],p[1::2])]
    def line(self,c,*p,w=1):
        self.d.line(self.pts(p),c,width=w)
    def poly(self,c,*p):
        self.d.polygon(self.pts(p),c)
    def box(self,c,x,y,a=None,b=None,oval=False):
        p,q=self.pts((x,y,x if a is None else a,y if b is None else b))
        (self.d.ellipse if oval else self.d.rectangle)([min(p[0],q[0]),min(p[1],q[1]),max(p[0],q[0]),max(p[1],q[1])],c)
    def dot(self,c,x,y,r,s=None):
        s=r if s is None else s
        self.box(c,x-r,y-s,x+r,y+s,True)

# Hand-lettered seven-row bitmaps, including short ascenders and descenders.
glyphs={
'F':'1f10101e101010','a':'00000e011f110f','t':'02020702020203',
'h':'10101619111111','e':'00000e111f100e','r':'00001619101010',
'O':'0e11111111110e','g':'00000f11110f010e','n':'00001619111111',
'i':'01000101010101','z':'00001f0204081f','M':'111b1515111111',
'y':'00001111110f010e','D':'1e11111111111e','s':'00000f100e011e',
'k':'10101214181412','o':'00000e1111110e','p':'00001e11111e1010',
'T':'1f040404040404','E':'1f10101e10101f','P':'1e11111e101010',
'!':'01010101010001','I':'07020202020207',"'":'03030100000000',
'v':'00001111110a04','w':'0000111115150a','.':'00000000000303',
' ':'00000000000000'}
def mask(ch):
    bits=np.unpackbits(np.frombuffer(bytes.fromhex(glyphs[ch]),dtype='u1')[:,None],axis=1)
    return bits[:,np.any(bits,axis=0)] if bits.any() else bits[:,:3]
def label(d,x,y,msg):
    for ch in msg:
        a=mask(ch)
        for j,i in zip(*a.nonzero()): d.box(K,x+i,y+j)
        x+=a.shape[1]+1
def bubble(im,x,y,lines,tip):
    widths=[sum(mask(c).shape[1]+1 for c in line)-1 for line in lines]
    w=max(widths)+10
    h=10*len(lines)+5
    d=Pen(im,x,y)
    for i,col in [(0,K),(1,H),(2,F)]:
        d.box(col,3,i,w-3,h-i)
        d.box(col,i,3,w-i,h-3)
        d.box(col,i+1,i+1,w-i-1,h-i-1)
    d.poly(K,tip,h-1,tip+8,h-1,tip-2,h+6)
    d.poly(F,tip+1,h-2,tip+8,h-2,tip,h+3)
    for i,line in enumerate(lines): label(d,(w-widths[i])//2,4+i*10,line)

def star(d,x,y):
    d.line(N,x-3,y,x+3,y)
    d.line(N,x,y-3,x,y+3)
    d.dot(Q,x,y,1)
    d.box(F,x,y)

def head(d,bounce,mode,zoom,closed,back):
    # Wind-swept tufts above a scalloped mane.
    for x,y,r in [(-10,-13,5),(9,-14,6),(-11,-19,6),(11,-19,5),(-7,-23,6),(6,-23,6),(0,-25,6)]:
        y+=bounce
        d.dot(S,x,y,r)
        d.dot(H,x,y-1,r-1)
        d.dot(F,x,y-2,r-2)
    for side in [-1,1]:
        for x,y in [(4,-26),(10,-23),(13,-17)]:
            y+=bounce
            d.poly(H,side*(x-4),y+4,side*(x+4),y+3,side*(x+6),y-4,side*x,y-2)
            d.poly(F,side*(x-5),y+2,side*(x+2),y+1,side*(x+5),y-4,side*x,y-2)
    if back:
        d.dot(H,0,-14,11,10)
        d.dot(W,0,-17,12,9)
        for x in range(-8,10,5): d.dot(F,x,-19+bounce,5)
        d.line(S,-7,-10,-3,-8,0,-9,3,-8,7,-11)
        return
    d.dot(K,0,-13,10,12)
    d.dot(A,0,-13,9,11)
    d.dot(P,0,-14,8,10)
    d.dot(L,-1,-16,7,7)
    d.dot(F,0,-25+bounce,6,2)
    for s in (-1,1):
        d.dot(R,s*10,-11,2,3)
        d.dot(P,s*10,-12,2)
        d.box(A,s*10,-12)
        d.dot(F,s*8,-22+bounce,4,3)
        d.dot(W,s*10,-19+bounce,2,4)
        d.line(R,s*2,-12,s*7,-12)
        d.box(F,s*2,-17,s*7,-13)
        d.box(K,s*4,-16,s*4+1,-14)
    if closed:
        d.box(P,2,-17,7,-13)
        d.line(K,2,-14,5,-15,7,-14)
    if mode=="yell":
        d.dot(R,0,-4,6,6)
        d.dot(K,0,-4,5,5)
        d.dot(V,0,-1,3,1)
        d.box(F,-3,-7,3,-6)
    else:
        d.line(K,-3,-3,-1,-4,1,-4,3,-3)
    r=4+zoom
    d.line(K,-8,-13,-9,-6,-8,-2,-6,0)
    for y in range(-11,-2,2): d.box(Y,-9,y)
    d.dot(K,-5,-15,r+1)
    d.dot(Y,-5,-15,r)
    d.dot(N,-5,-15,r-1)
    d.dot(W,-5,-15,r-2)
    d.dot(K,-6,-15,1+zoom//2)
    d.box(F,-7,-16)
    d.line(Q,-5,-14,-4,-15)
    for s in [-1,1]:
        lift=2 if s==-1 and zoom else 0
        d.poly(K,s,-16-lift,s*7,-18-lift,s*9,-21-lift,s,-19-lift)
        d.poly(F,s,-17-lift,s*7,-19-lift,s*10,-22-lift,s*4,-21-lift,s,-19-lift)
        # Rolled moustache ends
        y=-8 if mode!="yell" else -10
        d.poly(K,s,y-2,s*9,y,s*13,y,s*12,y-3,s*10,y-2,s*11,y-5,s*15,y-4,s*15,y+1,s*12,y+4,s*6,y+4,s,y+2)
        d.poly(H,s,y-1,s*9,y+1,s*13,y+1,s*14,y-2,s*14,y+1,s*11,y+3,s*6,y+3,s,y+1)
        d.line(F,s,y,s*7,y+1,s*12,y+2,s*14,y,s*13,y-3,s*11,y-3,w=2)
    d.dot(R,0,-10,3,2)
    d.dot(P,-1,-11,2)
    d.box(L,-2,-12,-1,-12)

def maestro(im,x,y,b,other,tip,*,bounce=0,lean=0,feet=((-6,25),(6,25)),mode='',zoom=0,closed=False,back=False,thumb=0,flip=False):
    layer=canvas(*im.size)
    d=Pen(layer,x,y,flip)
    # Tails and pinstriped trousers
    for s,(u,v) in zip((-1,1),feet):
        d.poly(B,s*6,6,s*10,23,s*2,16,0,9)
        knee=(round((u+3*s)/2),min(18,v-5))
        path=(s*2,11,*knee,u,v)
        d.line(K,*path,w=6)
        d.line(D,*path,w=4)
        d.line(G,s*2,14,*knee)
        d.dot(K,u+s,v+1,4,1)
        d.box(K,u-2,v,u+2,v+1)
        d.box(G,u+s*3,v)
    for s,(u,v) in zip((-1,1),(b,other)):
        elbow=(s*10 if u*s<12 else round(u*.68),max(3,round(v*.6))+2)
        path=(s*5,3,*elbow,u,v)
        d.line(K,*path,w=7)
        d.line(M,*path,w=5)
        d.line(C,*path,w=2)
        d.dot(C,*elbow,2)
        d.dot(Y,elbow[0],elbow[1]+1,1)
    d.poly(K,-8,1,0,-2,8,1,6,15,-6,15)
    d.poly(M,-7,1,0,-1,7,1,5,14,-5,14)
    d.poly(C,-6,1,0,1,0,13,-4,13)
    if not back:
        d.poly(K,-5,0,5,0,0,11)
        d.poly(F,-4,0,4,0,0,9)
        for s in (-1,1):
            d.line(V,s*6,2,s*4,4,s*5,5,s*2,9)
            for j in (10,13): d.box(Y,s*3,j,s*3+1,j+1)
            d.poly(K,0,3,s*3,1,s*3,5)
        d.box(D,-1,2,1,4)
    else:
        d.line(B,0,3,0,14)
        d.line(K,-5,11,5,11)
    head(Pen(layer,x+(-lean if flip else lean),y,flip),bounce,mode,zoom,closed,back)
    d.line(F,*b,*tip)
    d.dot(J,*tip,1)
    for hand in (b,other):
        u,v=hand
        d.dot(K,u,v,3)
        d.dot(H,u,v,2)
        d.box(F,u-2,v-1,u+1,v)
        d.box(S,u-1,v+1,u+1,v+1)
    if thumb:
        u,v=other
        d.box(K,u-3,v-2,u+3,v+3)
        d.box(F,u-2,v-2,u+2,v+2)
        d.line(S,u,v+2,u+2,v+2)
        d.line(S,u+1,v,u+2,v)
        d.line(K,u-2,v-1,u-1,v-2-thumb,w=4)
        d.line(F,u-2,v,u-1,v-2-thumb,w=2)
    put(im,stroke(layer))

def wave(i): return 2*pi*i/16
def banner(i):
    im=canvas(218,56)
    title=canvas(*im.size)
    d=Pen(title)
    x=3
    for n,ch in enumerate("FatherOrganizeMyDesktop"):
        a=mask(ch)
        y=20-round(3*max(0,cos(wave(i)-n*.54))**3)
        for j,k in zip(*a.nonzero()):
            d.box([F,W,W,H,Q,Q,U,U][j],x+k,y+j*2,x+k+(1 if k==0 and ch not in "aszoeOg" else 0),y+j*2+1)
        x+=a.shape[1]+2
    shade=stroke(title,N)
    put(im,stroke(shade),0,2)
    put(im,stroke(shade))
    t=wave(i)
    actor=canvas(82,66)
    maestro(actor,50,35,(-18,round(2+6*sin(t))),(19,round(2-5*sin(t))),(-30,round(-12+12*sin(t))),bounce=round(cos(t)))
    put(im,actor.resize((68,55),Image.Resampling.NEAREST),151,0)
    notes=canvas(*im.size)
    d=Pen(notes)
    for j,x in enumerate([19,57,108,137]):
        y=(47 if j%2 else 10)+round(2*sin(t+j))
        x+=round(2*cos(t+j))
        c=[Q,Y][j%2]
        d.dot(c,x,y,2,1)
        d.line(c,x+2,y,x+2,y-6,x+5,y-5,x+5,y-4)
    put(im,stroke(notes))
    return im

def icon(d,x,y,i):
    c=[Y,Q,V,E,H,C][i%6]
    d.box(K,x-3,y-3,x+3,y+3)
    d.box(N,x-2,y-2,x+2,y+2)
    d.box(c,x-2,y-2,x+2,y+1)
    d.box(F,x-2,y-2,x,y-2)
    d.box(W,x-1,y-1)
    d.line(H,x-1,y+4,x+1,y+4)

def screaming(i):
    im=canvas(112,80)
    d=Pen(im,4,37)
    d.box(K,7,31,33,36)
    d.box(Z,8,32,32,35)
    d.box(K,12,28,28,32)
    d.box(S,13,29,27,31)
    d.box(K,0,0,40,30)
    d.box(Z,1,1,39,29)
    d.box(J,1,1,38,1)
    d.box(S,3,3,37,25)
    d.box(K,4,4,36,24)
    d.box(N,5,5,35,23)
    d.poly(U,5,21,35,8,35,23,5,23)
    for j in range(18):
        x,y=6+(j*11)%27,6+(j*7)%14+(j//5)*2
        d.box([Y,V,E,H][j%4],x,y,x+2,y+2)
        d.box(W,x,y)
    d.box(Q,5,22,35,23)
    d.box(E,32,27,35,28)
    d.line(G,5,27,13,27)
    t=wave(i)
    loud=i<13
    maestro(im,85+i%2,44+i%2,(-20,7), (18,4+round(5*sin(3*t))),(-36,-7+round(6*cos(3*t))),lean=-8,bounce=1-3*(i%2),mode='yell' if loud else '',closed=loud)
    bubble(im,5,6+i%2,['TEMPO!'],30)
    if loud:
        for j in range(3):
            x=59-(i+j)%4
            y=39+5*(j-1)
            d=Pen(im)
            d.line(K,x,y,x-6,y+3*(j-1),w=3)
            d.line([Q,Y,Q][j],x,y,x-6,y+3*(j-1))
    return im

def conducting(i):
    im=canvas(112,80)
    t=wave(i)
    def wand(t):
        return (round(-32+10*cos(2*t)),round(-8+21*sin(2*t)))
    x,y=56+round(7*sin(t)),43+round(3*cos(2*t))
    flip=7<=i<=11
    for j in (1,2,3):
        u,v=wand(t-j*.12)
        star(Pen(im,x,y,flip),u,v)
    maestro(im,x,y,(-20+round(5*cos(2*t)),round(11*sin(2*t))), (18+round(5*sin(t)),round(12*cos(3*t))),wand(t),bounce=round(2*sin(3*t)),lean=round(4*cos(t)),feet=((-4,25),(16+round(5*cos(t)),12+round(8*sin(t)))),back=i in (6,7),flip=flip)
    return im

def card(im,h,value):
    d=Pen(im,68,21)
    d.box(K,14,0,17,22)
    d.box(O,15,0,16,22)
    d.box(K,-4,-h,36,h)
    if h<3:return
    d.box(Y,-3,1-h,35,h-1)
    d.box(F,-2,2-h,34,h-2)
    nums={'3':'71717','1':'26227','0':'75557','6':'74757','7':'71111','5':'74717','/':'11244','.':'00001'}
    x=16-(5*len(value)-2)//2
    for ch in value:
        for j,row in enumerate(nums[ch]):
            for k in range(3):
                if int(row)&(4>>k):d.box(N,x+k,j-2,x+k,j-2)
        x+=5

def inspecting(i):
    im=canvas(112,80)
    for j in range(6): icon(Pen(im),6+9*(j%2),29+11*(j//2)+round(sin(wave(i))),j)
    card(im,2 if i in (4,9) else 8,['3/10','6/10','7.5/10'][min(i//5,2)])
    nod=[0]*12+[2,4,2,0]
    z=[0,1,2,2,1,0,1,2,2,1,0,1,0,0,0,0][i]
    maestro(im,49,44+nod[i],(-17,12),(34,-4),(-25,-2),lean=-6,zoom=z,bounce=i%2)
    if i in (2,3,7,8,11): star(Pen(im),33+i%2,25-i%2)
    return im

def approved(i):
    im=canvas(112,80)
    turning=i>=12
    u=min(i,7) if not turning else 0
    maestro(im,30,44,(-16,9),(24,11-2*u),(-25,-5+i%3),thumb=max(0,u-1),closed=i in (3,5,8,9,11),lean= -4 if turning else 2,back=turning,flip=turning,bounce=i%2)
    bubble(im,53,5,["I've seen","worse."],13)
    return im

def rollback(i):
    im=canvas(112,80)
    t=min(1,max(0,(i-3)/7))
    if i>13:t=(16-i)/3
    x=74+round(11*t)
    y=44+round(2*sin(wave(i)))
    d=Pen(im)
    edge=x-17
    left=4+round(t*t*59)
    d.poly(K,left,55,edge, y+7,edge+3,70,left+2,72)
    d.poly(U,left+1,56,edge-1,y+9,edge+2,69,left+3,71)
    d.line(Q,left+2,57,edge-1,y+10)
    d.line(N,left+4,69,edge-3,y+13,edge,68,w=2)
    for j in range(12):
        a=j%4*12+9
        b=j//4*12+19
        f=min(1,max(0,t*1.6-j*.05))
        icon(d,round(a+(1-f)*(((j*7)%9)-4)+5*sin(pi*f)),round(b+(1-f)*(13+(j*11)%10)-9*sin(pi*f)),j)
    arrow=canvas(*im.size)
    d=Pen(arrow,48,7+round(sin(wave(i))))
    d.line(Y,6,7,6,3,3,0,-5,0,w=3)
    d.poly(Y,-4,-4,-4,4,-9,0)
    put(im,stroke(arrow))
    maestro(im,x,y,(17,6),(-17,8),(21,-15+round(t*12)),lean=round(-3+6*t),bounce=i%2,feet=((-10,25),(10,25)))
    return im

def build():
    sheet=Image.new("RGB",(4*112*3+32, 2*56*3+5*80*3+56),'#323e55')
    for row,scene in enumerate((banner,screaming,conducting,inspecting,approved,rollback)):
        frames=[]
        for i in range(16):
            im=scene(i)
            left,top,right,bottom=im.getbbox()
            assert min(left,top,im.width-right,im.height-bottom)>0, (scene,i,im.getbbox())
            frames.append(im.resize((im.width*4,im.height*4),Image.Resampling.NEAREST))
        path=OUT/(scene.__name__+'.gif')
        frames[0].save(path,save_all=True,append_images=frames[1:],transparency=0,background=0,disposal=2,loop=0,duration=100,optimize=False)
        with Image.open(path) as gif:
            print(path.name,gif.size,gif.n_frames,path.stat().st_size)
            assert gif.n_frames==16 and path.stat().st_size<400000
            assert gif.info['loop']==0 and gif.info['transparency']==0
            samples=[0,3,7,11] if row==0 else [1,6,10,13]
            for i in range(gif.n_frames):
                gif.seek(i)
                rgba=gif.convert('RGBA')
                assert gif.disposal_method==2 and rgba.getchannel('A').getextrema()==(0,255)
                assert gif.info['duration']==100
                expected=frames[i].convert("RGBA")
                expected.putalpha(frames[i].point([0]+[255]*255,"L"))
                assert np.array_equal(np.asarray(rgba),np.asarray(expected))
                if i in samples:
                    col=samples.index(i)
                    pos=(4+col%2*680,4+col//2*176) if row==0 else (4+col*344,356+(row-1)*248)
                    tile=Image.new('RGB',(rgba.width*3//4,rgba.height*3//4),('#859bb1' if col%2 else '#c3d2da'))
                    small=rgba.resize(tile.size,Image.Resampling.NEAREST)
                    tile.paste(small,(0,0),small)
                    sheet.paste(tile,pos)
    sheet.save(SRC/'contact_sheet.png')

if __name__=='__main__':
    build()
