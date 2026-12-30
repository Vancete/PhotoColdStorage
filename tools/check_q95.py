"""Control independiente de copias JPEG, de los segmentos APP/COM y de las fechas."""
from pathlib import Path
import argparse
import hashlib
import json
import math

def sha(path):
    with path.open('rb') as f:
        return hashlib.file_digest(f,'sha256').digest()

def segments(path):
    metadata=[]
    with path.open('rb') as stream:
        if stream.read(2)!=b'\xff\xd8':raise ValueError(path.name)
        while True:
            if stream.read(1)!=b'\xff':raise ValueError(path.name)
            code=stream.read(1)
            while code==b'\xff':code=stream.read(1)
            if code in (b'\xda',b'\xd9'):break
            if len(code)!=1:raise EOFError(path.name)
            n=int.from_bytes(stream.read(2),'big')-2
            if n<0:raise ValueError(path.name)
            data=stream.read(n)
            if len(data)!=n:raise EOFError(path.name)
            if 224<=code[0]<=239 or code[0]==254:
                metadata.append((code,data))
    return metadata

def check_previews(src,copy,meta_in,meta_out):
    """Auditoría del caso MPF. Pillow interpreta el índice y abre cada imagen."""
    import struct
    from PIL import Image
    if len(meta_in)!=len(meta_out):raise AssertionError('Cambio en el número de segmentos')
    changed=[(a,b) for a,b in zip(meta_in,meta_out) if a!=b]
    if len(changed)!=1:raise AssertionError('Cambio en más de un segmento')
    (code,old),(code2,new)=changed[0]
    if code!=code2 or code!=b'\xe2' or not old.startswith(b'MPF\0') or len(old)!=len(new):
        raise AssertionError('Diferencia fuera del índice MPF')
    original=src.read_bytes()
    restored=copy.read_bytes()
    delta=len(restored)-len(original)
    if delta>=0:raise AssertionError('Longitud MPF inesperada')
    with Image.open(src) as a, Image.open(copy) as b:
        first=a.mpinfo[0xb002]
        second=b.mpinfo[0xb002]
        assert a.n_frames==b.n_frames==len(first)==len(second)>=2
        n=first[0]['Size']
        assert n+delta==second[0]['Size']
        assert original[n-2:]==restored[n+delta-2:]
        start=original.index(old)+4
        assert restored.index(new)+4==start
        endian={b'II':'<',b'MM':'>'}[old[4:6]]
        ifd=4+struct.unpack_from(endian+'I',old,8)[0]
        tags=struct.unpack_from(endian+'H',old,ifd)[0]
        entries={k:v for k,t,s,v in struct.iter_unpack(endian+'HHII',old[ifd+2:ifd+2+12*tags])}
        table=4+entries[0xb002]
        expect=bytearray(old)
        for i,(before,after) in enumerate(zip(first,second)):
            field='DataOffset' if i else 'Size'
            spec=before.copy()
            spec[field]+=delta
            assert spec==after
            struct.pack_into(endian+'I',expect,table+16*i+(8 if i else 4),spec[field])
            a.seek(i);b.seek(i)
            a.load();b.load()
            assert a.size==b.size
            if i:
                pos=start+before['DataOffset']
                end=pos+before['Size']
                assert n<=pos<end<=len(original)
                assert original[pos:end]==restored[pos+delta:end+delta]
                assert a.tobytes()==b.tobytes()
        if expect!=new:raise AssertionError('Algún otro campo MPF ha cambiado')
        return len(first)-1

def pixel_errors(a,b):
    # Histograma exacto de diferencias absolutas entre canales RGB de 8 bits.
    from PIL import Image,ImageChops
    with Image.open(a) as src, Image.open(b) as result:
        if src.size!=result.size:raise AssertionError('Han cambiado las dimensiones')
        rgb1=src if src.mode=='RGB' else src.convert('RGB')
        rgb2=result if result.mode=='RGB' else result.convert('RGB')
        hist=ImageChops.difference(rgb1,rgb2).histogram()
        counts=[sum(hist[x::256]) for x in range(256)]
        samples=src.width*src.height*3
        assert sum(counts)==samples
        squared=sum(count*i*i for i,count in enumerate(counts))
        return counts,squared

def compare(original,destination,reference=None,pixels=False):
    files=sorted(p for p in original.rglob('*') if p.is_file() and p.suffix.lower() in ('.jpg','.jpeg','.jfif','.jpe'))
    if not files:raise ValueError('No hay JPEG de entrada')
    result={'files':len(files),'source_bytes':0,'copied_bytes':0,'changed':0,'app_com_matched':0,
            'metadata_segments':0,'exif_present':0,'timestamps_matched':0,
            'metadata_matched':0,'mpf_rebased':0,'mpf_previews_checked':0}
    if reference:result['reference_sha256_matched']=0
    pixel_count=[0]*256
    squared_total=0
    psnrs=[]
    for p in files:
        name=p.relative_to(original)
        dst=destination/name
        src=p.stat()
        out=dst.stat()
        result['source_bytes']+=src.st_size
        result['copied_bytes']+=out.st_size
        if out.st_size>src.st_size:raise AssertionError('La copia ha crecido')
        result['changed']+=int(src.st_size!=out.st_size or sha(p)!=sha(dst))
        result['timestamps_matched']+=int(src.st_mtime_ns==out.st_mtime_ns)
        app=segments(p)
        result['metadata_segments']+=len(app)
        result['exif_present']+=int(any(b.startswith(b'Exif\0\0') for _,b in app))
        copied_segments=segments(dst)
        if app==copied_segments:
            result['app_com_matched']+=1
        else:
            result['mpf_previews_checked']+=check_previews(p,dst,app,copied_segments)
            result['mpf_rebased']+=1
        result['metadata_matched']+=1
        if pixels:
            counts,squared=pixel_errors(p,dst)
            squared_total+=squared
            pixel_count=[x+y for x,y in zip(pixel_count,counts)]
            if squared:
                psnrs.append(10*math.log10(255**2*sum(counts)/squared))
        if reference:
            result['reference_sha256_matched']+=int(sha(dst)==sha(reference/name))
    if pixels:
        samples=sum(pixel_count)
        result['rgb_samples']=samples
        result['rgb_identical_files']=len(files)-len(psnrs)
        result['rgb_psnr_global_db']=round(10*math.log10(255**2*samples/squared_total),4) if squared_total else None
        result['rgb_psnr_changed_mean_db']=round(sum(psnrs)/len(psnrs),4) if psnrs else None
        result['rgb_psnr_min_db']=round(min(psnrs),4) if psnrs else None
        result['rgb_mae']=round(sum(n*v for v,n in enumerate(pixel_count))/samples,5)
        for limit in (2,5,10):
            result[f'rgb_difference_le_{limit}_percent']=round(100*sum(pixel_count[:limit+1])/samples,5)
    result['percent']=round(100*result['copied_bytes']/result['source_bytes'],5)
    print(json.dumps(result,indent=2))
    if any(v!=len(files) for k,v in result.items() if k.endswith('_matched') and k!='app_com_matched'):
        raise AssertionError('Alguna comprobación no coincide')
    return result

if __name__=='__main__':
    parser=argparse.ArgumentParser()
    parser.add_argument('original',type=Path)
    parser.add_argument('destination',type=Path)
    parser.add_argument('--reference',type=Path)
    parser.add_argument('--out',type=Path)
    parser.add_argument('--pixels',action='store_true',help='Calcular PSNR y MAE de los JPEG decodificados con Pillow')
    a=parser.parse_args()
    out=compare(a.original,a.destination,a.reference,a.pixels)
    if a.out:a.out.write_text(json.dumps(out,indent=2)+'\n',encoding='utf-8')
