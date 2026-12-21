# Sprite routines adapted from assets/gifs/src/make.py.
import numpy as np
from PIL import Image, ImageDraw, ImageFilter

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

def head(d,bounce,mode,zoom,closed,back,twitch,jaw):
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
    A,P,L = (M,C,V) if mode=="yell" else (9,10,11)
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
        d.dot(R,0,-4+jaw,6,6+jaw)
        d.dot(K,0,-4+jaw,5,5+jaw)
        d.dot(V,0,-1+2*jaw,3,1)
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
        lift=2 if s==-1 and zoom else (twitch if s==1 else 0)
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

def maestro(im,x,y,b,other,tip,*,bounce=0,lean=0,feet=((-6,25),(6,25)),mode='',zoom=0,closed=False,back=False,thumb=0,flip=False,twitch=0,jaw=0,cross=False):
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
    head(Pen(layer,x+(-lean if flip else lean),y,flip),bounce,mode,zoom,closed,back,twitch,jaw)
    if cross:
        for sign in (-1,1):
            arm=Pen(layer,x,y,sign<0)
            for col,width in [(K,8),(M,6),(C,3)]:
                arm.line(col,-10,6,-8,9,5,5,w=width)
            arm.line(V,-8,7,3,4)
            arm.line(K,3,3,5,8,w=2)
            arm.line(H,3,4,4,7)
            arm.dot(K,7,4,3)
            arm.dot(F,7,4,2)
            arm.line(S,6,5,8,5)
        put(im,stroke(layer))
        return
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

