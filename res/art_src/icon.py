"""Render the icon independently on each pixel grid."""
from actor import *
from pathlib import Path
HERE=Path(__file__).resolve().parent

def tiny():
    rows=[
    '......kkkk......',
    '.kk.kkffffkk.kk.',
    'kfkkffffffffkkfk',
    'khkffhvvvvhffkhk',
    '.khfrvvkvvvrfhk.',
    '..kffvkvkvvffk..',
    '.khkfffvvfffkhk.',
    '.khykkkffkkkrhk.',
    '..ykfkykkfkfk...',
    '..kyqfyvvffckk..',
    '.kfkyycvvcckkfk.',
    '.kfhkffffffkhfk.',
    '..kfkkkkkkkkfk..',
    '...kkfgffgfkk...',
    '....kkcccrkk....',
    '......kkkk......']
    im=canvas(16,16)
    im.putdata([globals()[c.upper()] if c!='.' else 0 for row in rows for c in row])
    return im

def portrait(n):
    # Optical corrections for lens, brow, steam, whiskers and teeth.
    radius,brow,jet,curl,teeth,heavy={
        24:(3,1,2,1,2,1),32:(4,2,2,2,3,1),
        48:(6,3,3,3,4,2),64:(8,4,4,4,5,2)}[n]
    im=canvas(n,n)
    d=Pen(im)
    def q(a): return round(1+(n-3)*a/63)
    def points(p): return [q(v) for v in p]
    def oval(c,*p): d.box(c,*points(p),oval=True)
    def line(c,*p,w=1): d.line(c,*points(p),w=w)
    def poly(c,*p): d.poly(c,*points(p))
    def mirror(p): return [63-a if i%2==0 else a for i,a in enumerate(p)]
    for x,y,r in [(31,10,10),(22,13,10),(41,13,10),(15,20,8),(48,20,8),
                  (11,28,9),(52,28,9),(12,36,7),(51,36,7)]:
        oval(S,x-r,y-r,x+r,y+r)
        oval(H,x-r,y-r,x+r,y+r-3)
        oval(F,x-r+2,y-r,x+r-1,y+r-6)
    for m in [list,mirror]:
        poly(H,*m([18,20,11,18,9,11,18,14,20,8,23,17]))
        poly(F,*m([19,19,12,16,9,11,18,14,20,8,23,17]))
        poly(W,*m([14,32,5,30,1,22,10,25,16,21]))
        oval(K,*m([7,31,18,44]))
        oval(C,*m([9,32,18,42]))
        line(V,*m([10,36,12,35,14,37]),w=heavy)
    oval(K,12,8,51,63)
    oval(M,14,10,49,61)
    oval(C,15,10,48,56)
    oval(V,18,11,45,37)
    oval(F,22,5,40,12)
    for m in [list,mirror]:
        poly(F,*m([12,20,15,12,25,9,24,14,18,15,14,23]))
        # Steam jets with a dark separating edge.
        for col,width in [(K,jet+2),(W,jet)]:
            line(col,*m([8,26,4,18,5,11]),w=width)
        for x,y,r in [(5,10,jet-1),(7,5,jet),(4,4,jet-1)]:
            X,cy=points(m([x,y]))
            X=max(r+1,min(n-2-r,X))
            cy=max(r+1,cy)
            d.dot(H,X,cy,r)
            d.dot(F,X,cy-1,max(1,r-1))
    # Tension mark
    for p in [[27,15,30,16,30,18],[34,18,34,16,37,15],
              [27,22,30,21,30,20],[34,20,34,21,37,22]][:4 if n>=32 else 2]:
        line(B,*p,w=heavy)
    for m in [list,mirror]:
        oval(K,*m([17,25,30,39]))
        oval(F,*m([18,27,29,37]))
        oval(K,*m([24,29,27,35]))
    line(K,14,33,12,46,15,53,20,57,w=heavy)
    for y in range(37,51,4): d.box(Y,q(13),q(y))
    x,y=q(21),q(32)
    for r,c in [(radius+1,K),(radius,Y),(radius-heavy,N),(radius-heavy-1,W)]:
        d.dot(c,x,y,r)
    d.dot(K,q(23),y,max(1,radius//3))
    line(Q,16,33,19,30,w=heavy)
    line(K,18,39,21,36,19,34,21,32)
    if n>=32: line(K,19,34,15,35)
    for m in [list,mirror]:
        poly(K,*m([10,16,19,19,31,26,31,31,17,25]))
        poly(H,*m([9,15,17,17,15,14,24,19,31,25,31,29,16,24]))
        line(F,*m([14,18,22,21,30,25]),w=brow)
    oval(K,19,44,44,60)
    d.box(F,q(23),q(50),q(40),q(57))
    for j in range(1,teeth):
        u=q(23+17*j/teeth)
        d.line(G,u,q(51),u,q(57))
    if n>=32: line(D,23,54,40,54)
    for m in [list,mirror]:
        poly(K,*m([31,39,18,44,12,44,14,40,10,38,5,41,5,47,10,52,18,54,31,49]))
        poly(H,*m([31,42,17,46,8,44,8,48,14,52,20,52,31,48]))
        line(F,*m([31,44,20,48,14,48,9,46,9,42,12,41]),w=curl)
        if n>=32:
            oval(K,*m([6,38,15,46]))
            oval(F,*m([7,39,14,46]))
            oval(K,*m([10,42,15,45]))
            line(F,*m([9,45,12,48,16,48]),w=curl)
    oval(B,25,36,38,45)
    oval(V,26,35,37,42)
    line(P,28,38,31,37,w=heavy)
    if n==24:
        d.box(F,9,19,14,20)
        for u in (10,13): d.box(G,u,19,u,20)
        d.box(K,14,12,17,14)
        d.box(F,14,12,16,13)
        d.box(K,14,12,14,13)
        d.box(W,7,11,9,13)
        d.box(K,9,12,9,13)
        d.line(N,6,14,8,13,7,12)
    return stroke(im)

def rgba(im):
    im.info['transparency']=0
    return im.convert('RGBA')

if __name__=='__main__':
    sizes=[16,24,32,48,64,256]
    frames=[rgba(tiny())]+[rgba(portrait(n)) for n in sizes[1:-1]]
    frames.append(frames[-1].resize((256,256),0))
    path=HERE.parent/'fomd.ico'
    frames[-1].save(path,sizes=[im.size for im in frames],append_images=frames[:-1])
    ico=Image.open(path).ico
    preview=Image.new('RGB',(800,600))
    for j,bg in enumerate(['#eff3fa','#222432']):
        preview.paste(bg,(0,j*300,800,j*300+300))
        for i,(n,im) in enumerate(zip(sizes,frames)):
            actual=ico.getimage((n,n))
            assert actual.tobytes()==im.tobytes()
            x=57+i*104 if i<5 else 658
            preview.paste(im,(x-n//2,j*300+(80 if i<5 else 150)-n//2),im)
            if i<5:
                big=im.resize((n*(96//n),)*2,0)
                preview.paste(big,(x-big.width//2,j*300+203-big.height//2),big)
    preview.save(HERE/'icon_preview.png')


