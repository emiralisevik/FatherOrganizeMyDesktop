"""Generate native strips and their timing manifest."""
from pathlib import Path
import json
from actor import Pen, maestro, canvas, K, Y, V, J
from PIL import Image

OUT=Path(__file__).resolve().parents[1]/'sprites'
def render(name,i):
    im=canvas(100,100)
    x,y=50,50
    if name=='idle':
        tap=[0,1,3,0][i]
        maestro(im,x,y,(-9,6),(9,6),None,cross=True,
                feet=((-6,25),(6+tap//2,25-tap)),twitch=[0,0,2,1][i])
    if name=='busy':
        # Baton grip, tip, free glove, body dip and hair lag.
        grip,tip,hand,dip,hair=[
            ((-19,-12),(-23,-29),(17,-6),-1,1),
            ((-21,-4),(-32,-16),(21,1),0,-1),
            ((-16,10),(-31,19),(19,10),2,-2),
            ((-13,6),(-30,6),(15,5),1,1),
            ((-17,-5),(-32,-14),(12,-3),0,2),
            ((-20,-10),(-28,-26),(18,-9),-1,0),
            ((-17,5),(-32,2),(20,-2),1,-2),
            ((-18,1),(-29,-13),(18,1),0,1)][i]
        maestro(im,x,y+dip,grip,hand,tip,bounce=hair,lean=[1,-1,-3,-2,1,2,0,1][i],
                feet=((-7,25-dip),(8,25-dip)))
    if name=='approve':
        maestro(im,x,y,(-15,10),(22,[5,0,-2,0][i]),(-24,-5),
                thumb=[2,5,6,5][i],closed=i==2,twitch=[0,1,-1,2][i],lean=-1)
    if name=='scream':
        x-=3
        lean=[4,7,9,8,9,6][i]
        dip=[0,1,2,1,2,1][i]
        maestro(im,x,y+dip,(-17,8-dip),(17,7-dip),(-26,-7-dip),
                mode='yell',bounce=[1,0,-2,0,-2,1][i],closed=i in (2,4),
                lean=lean,jaw=[0,1,2,1,2,0][i],feet=((-8,25-dip),(6,25-dip)))
        d=Pen(im,x+lean,y+dip-2)
        for j in [-1,0,1]:
            end=[19,21,23,20,23,21][i]-abs(j)
            for c,w in [(K,3),([V,Y,J][j+1],1)]:
                d.line(c,13,3*j,end,7*j,w=w)
    im.info['transparency']=0
    return im.convert('RGBA')

if __name__=='__main__':
    OUT.mkdir(exist_ok=True)
    anims={k:dict(frames=n,ms=t) for k,n,t in
           [('idle',4,250),('busy',8,85),('scream',6,90),('approve',4,180)]}
    seq={k:[render(k,i) for i in range(v['frames'])] for k,v in anims.items()}
    bounds=list(zip(*(im.getbbox() for frames in seq.values() for im in frames)))
    box=tuple(f(a) for f,a in zip((min,min,max,max),bounds))
    w,h=box[2]-box[0],box[3]-box[1]
    print(box,w,h)
    assert max(w,h)<=64
    for k,frames in seq.items():
        strip=Image.new('RGBA',(w*len(frames),h))
        for i,im in enumerate(frames):
            strip.paste(im.crop(box),(w*i,0))
        strip.save(OUT/(k+'.png'))
    (OUT/'sprites.json').write_text(json.dumps(dict(frame_w=w,frame_h=h,anims=anims),indent=2)+'\n')

