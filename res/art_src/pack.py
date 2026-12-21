"""Pack native strips in frame-major order with straight RGBA channels."""
import json
from pathlib import Path
import struct
from PIL import Image

ROOT=Path(__file__).resolve().parents[1]/'sprites'
HEADER=struct.Struct('<4s4H')

def pack():
    meta=json.loads((ROOT/'sprites.json').read_text())
    w,h=meta['frame_w'],meta['frame_h']
    for name,anim in meta['anims'].items():
        count,ms=anim['frames'],anim['ms']
        png=ROOT/(name+'.png')
        raw=png.with_suffix('.rgba')
        with Image.open(png) as src:
            if src.size!=(count*w,h):
                raise ValueError(f'Unexpected dimensions for {png}')
            strip=src.convert('RGBA')
        with raw.open('wb') as out:
            out.write(HEADER.pack(b'FSPR',w,h,count,ms))
            for i in range(count):
                out.write(strip.crop((i*w,0,(i+1)*w,h)).tobytes())
        with raw.open('rb') as f:
            assert HEADER.unpack(f.read(12))==(b'FSPR',w,h,count,ms)
            restored=Image.new('RGBA',strip.size)
            for i in range(count):
                frame=Image.frombytes('RGBA',(w,h),f.read(w*h*4))
                assert frame.getbbox() and frame.getchannel('A').getextrema()==(0,255)
                restored.paste(frame,(i*w,0))
            assert not f.read(1) and restored.tobytes()==strip.tobytes()
        print(name,strip.size,png.stat().st_size,raw.stat().st_size)

if __name__=='__main__':
    pack()
