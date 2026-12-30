"""Pruebas de caja negra en un directorio temporal. Dependencias de prueba: Pillow y numpy."""
import base64, hashlib, io, json, threading, os, random, re, subprocess, sys
from pathlib import Path
from tempfile import TemporaryDirectory
import numpy as np
from PIL import Image

ROOT=Path(__file__).resolve().parents[1]
CLI=Path(sys.argv[1]).resolve() if len(sys.argv)>1 else ROOT/'target/release/pcs-cli.exe'
rng=np.random.default_rng(42)
def image(w,h,mode="RGB"):
    y,x=np.mgrid[0:h,0:w]
    n={'RGB':3,'L':1,'CMYK':4}[mode]
    a=np.stack([127.+86*np.sin(x/17+c)*np.cos(y/23-c)+rng.normal(0,6,(h,w)) for c in range(n)],-1).clip(0,255).astype(np.uint8)
    return Image.frombytes(mode,(w,h),a.tobytes())
def encode(im,**opt):
    buf=io.BytesIO()
    im.save(buf,'JPEG',**opt)
    return buf.getvalue()
def run(*a,isa=None,ok=True,expected=None):
    env=os.environ.copy()
    if isa:env['PCS_ISA']=isa
    r=subprocess.run([CLI,*a,'--json'],capture_output=True,env=env,timeout=300)
    assert r.returncode==(expected if expected is not None else int(not ok)),(a,r.returncode,r.stdout[-700:],r.stderr[-700:])
    return [json.loads(line) for line in r.stdout.splitlines()]
def metadata(data):
    out=[]
    i=2
    while data[i+1]!=218:
        size=int.from_bytes(data[i+2:i+4],'big')
        if 224<=data[i+1]<=239 or data[i+1]==254:out.append(data[i:i+size+2])
        i+=size+2
    return out

def make_mpf(main,previews,order):
    """Genera el índice MPF a partir de las longitudes de los JPEG sintéticos."""
    import struct
    pack=lambda fmt,*values:struct.pack(order+fmt,*values)
    sig=b'II' if order=='<' else b'MM'
    n=1+len(previews)
    data=sig+pack('HIH',42,8,3)+pack('HHI',0xb000,7,4)+b'0100'
    data+=pack('HHII',0xb001,4,1,n)+pack('HHIII',0xb002,7,16*n,50,0)
    assert len(data)==50
    size=len(data)+n*16+40
    primary=len(main)+size+8
    data+=pack('IIIHH',0xa0030000,primary,0,2,3 if n==3 else 0)
    tail=b''
    for i,small in enumerate(previews,1):
        tail+=bytes(i*11)
        data+=pack('IIIHH',0x40010000+i,len(small),primary+len(tail)-10,0,0)
        tail+=small
    data=data.ljust(size,b'\0')
    marker=b'\xff\xe2'+(size+6).to_bytes(2,'big')+b'MPF\0'+data
    return main[:2]+marker+main[2:]+tail

def suite(d):
    # SHA-256 de los JPEG originales de la muestra PCS, con tres submuestreos distintos.
    expected=[
        "04b8e8d6e0acb4e3d378b8dc3a585277749bc6d93cf7af1e8d296a50e85df3fd",
        "eb223052a26e1b1fd2ade7e2dfdd1a0ab203d80f2fe7685f5a55b7d61474a4db",
        "58909da25e82c1a5af0212ffa5a2fb9b07f54fd60d3871721f36cc9273ecce3b",
    ]
    archive=d/'muestra.PCS'
    archive.write_bytes((ROOT/'tests/fixtures/fotos.bin').read_bytes())
    run('x',archive,d/'muestra')
    assert run('comparar',archive,d/'muestra')[-1]['identical']==3
    for i,signature in enumerate(expected):
        restored=(d/'muestra'/f'fuente{i}.jpg').read_bytes()
        assert hashlib.sha256(restored).hexdigest()==signature,i
    print('Muestra PCS · 3 de 3 SHA-256',flush=True)
    src=d/'origen'
    contents={}
    for ss in range(3):
        for q in (35,80,95,100):
            contents[f'{ss}/cámara_{q}.jpg']=encode(image(333,217),quality=q,subsampling=ss)
    for w,h in [(1,1),(3,7),(33,33),(405,1),(1,4100),(300,7),(7,300)]:
        contents[f'{w}x{h}.JPG']=encode(image(w,h),quality=92)
    contents['copia 1.jpg']=contents['1/cámara_95.jpg']
    contents['blanco y negro.jpeg']=encode(image(200,150,'L'),quality=92)
    contents['CMYK.jpg']=encode(image(161,110,'CMYK'),quality=90)
    contents['progresivo.jpg']=encode(image(442,220),progressive=True,quality=87)
    contents['optimizado.jpg']=encode(image(412,202),quality=90,optimize=True)
    contents['reinicio.jpg']=encode(image(317,255),restart_marker_blocks=3,quality=97)
    contents['cola.jpg']=contents['0/cámara_95.jpg']+rng.bytes(333)
    contents['truncado.jpg']=contents['1/cámara_80.jpg'][:-347]
    contents['mezcla.jpg']=contents['0/cámara_95.jpg']+contents['1/cámara_95.jpg']
    exif=Image.Exif();exif[274]=6;exif[271]='Astra';exif[272]='Test'
    contents['día 1/東京/📷_prueba.jpg']=encode(image(600,384),quality=100,exif=exif,comment=contents['33x33.JPG'])
    def segment(code, payload):
        return bytes([255,code])+(len(payload)+2).to_bytes(2,'big')+payload
    # Perfil ICC en varios fragmentos, paquete XMP, comentario con nulos y APP
    # propietario. No se interpreta el contenido para conservarlo sin cambios.
    with_extras=encode(image(516,301),quality=100,subsampling=0,optimize=True,exif=exif,
                       icc_profile=rng.bytes(97000),comment=b'antes\x00despu\xc3\xa9s')
    xmp=segment(225,b'http://ns.adobe.com/xap/1.0/\0<x:xmpmeta>prueba</x:xmpmeta>')
    app15=segment(239,b'Astra\0\xff\x00\x90'+rng.bytes(303))
    extra_key='día 1/marcadores.JPG'
    contents[extra_key]=with_extras[:2]+xmp+app15+with_extras[2:]+b'prueba de cola'
    contents['multipagina.jpg']=with_extras[:2]+segment(226,b'MPF\0'+rng.bytes(80))+with_extras[2:]
    previews=[encode(image(120,80),quality=89),encode(image(320,216),quality=92)]
    multi={'nikon.jpg':make_mpf(with_extras,previews,'<'),
           'bigendian.jpg':make_mpf(with_extras,previews[:1],'>')+bytes(32642)}
    contents.update(multi)
    contents['cola con datos.jpg']=multi['bigendian.jpg']+b'contenido desconocido'
    invalid=['cola con datos.jpg']
    for label,offset,value in [('tipo',16,0x40020001),('posición',24,10),
                               ('longitud',20,0xffffffff),('solapamiento',40,0),('principal',4,300),
                               ('tabla',-8,20),('cantidad',-20,0xffffffff)]:
        data=bytearray(multi['nikon.jpg'])
        pos=10+50+offset
        data[pos:pos+4]=value.to_bytes(4,'little')
        key='índice '+label+'.jpg'
        contents[key]=bytes(data)
        invalid.append(key)
    contents.update({'notas.txt':b'casa y rio\n'*3000,'vacío':b'','cero':b'','corto.jpg':b'\xff\xd8\xff','binario.raw':rng.bytes(50000),'falso.mov':b'\0\0\0\x14ftypqt  '+rng.bytes(10)})
    for name,b in contents.items():
        p=src/name;p.parent.mkdir(parents=True,exist_ok=True);p.write_bytes(b)
    def compare(out):
        for name,b in contents.items():
            assert (out/name).read_bytes()==b,name
            assert (out/name).stat().st_mtime_ns==(src/name).stat().st_mtime_ns,name
    arc=d/'fotos.pcs'
    before_files=list(d.iterdir())
    sample=run('medir',src,'-t','1','--profile','rapid')[-1]
    assert list(d.iterdir())==before_files
    actual=run('a',d/'ensayo.pcs',src,'-t','1','--profile','rapid')[-1]
    for key in ('files','size','packed','parts','converted'):
        assert sample[key]==actual[key],(key, sample, actual)
    print('Medición en memoria idéntica al archivo',flush=True)
    stat=run('a',arc,src,'-t','4')[-1]
    assert stat['files']==len(contents) and stat['converted']==0 and stat['packed']==arc.stat().st_size
    data=arc.read_bytes()
    assert data[:8]==data[-8:]==b'PCS\r\n\x1a\n\0'
    wrong=arc.with_suffix('.zip')
    run('a',wrong,src,ok=False)
    assert not wrong.exists()
    wrong.write_bytes(data)
    run('l',wrong,ok=False)
    rows=run('l',arc)
    print(stat,flush=True)
    assert sum(x.get('codec')=='Duplicado' for x in rows)>=2
    assert any(x.get('codec')=='Neuronal' for x in rows)
    run('c',arc)
    audit=run('comparar',arc,src)[-1]
    assert audit['identical']==audit['files']==len(contents)
    subset=run('comparar',arc,src,'--only','1,2')[-1]
    assert subset['identical']==subset['files']==2
    index=subprocess.run([CLI,'--bridge'],input=(json.dumps(dict(op='l',archive=str(arc),previews=True))+'\n').encode(),capture_output=True,check=True)
    items=[json.loads(line) for line in index.stdout.splitlines()][1:]
    reused=0
    for item in items:
        if item['thumbOf'] is not None:
            original=items[item['thumbOf']]
            assert original['id']<item['id'] and item['hash']==original['hash']
            assert item['thumb'] is None
            item['thumb']=original['thumb']
            if item['thumb']:reused+=1
    assert reused>=1
    by_name={v['name']:v for v in items}
    fallback=subprocess.run([CLI,'--bridge'],input=(json.dumps(dict(op='l',archive=str(arc),previews=True,jpeg=True))+'\n').encode(),capture_output=True,check=True)
    for line in fallback.stdout.splitlines()[1:]:
        small=json.loads(line);native=by_name[small['name']]
        assert bool(small['thumb'])==(bool(native['thumb']) and native['thumbOf'] is None)
        if small['thumb']:
            a,b=(Image.open(io.BytesIO(base64.b64decode(x['thumb']))) for x in (small,native))
            assert (a.format,b.format)==('JPEG','WEBP') and a.size==b.size
    print('Sin miniatura',[(n,t['codec']) for n,t in by_name.items() if not t['thumb']],flush=True)
    for key in ['progresivo.jpg','CMYK.jpg','reinicio.jpg','copia 1.jpg']:
        assert by_name[key]['thumb'],key
    assert by_name['progresivo.jpg']['meta']['width']==442
    for i,isa in enumerate([None,'avx2','scalar']):
        out=d/f'out{i}';run('x',arc,out,'-t',str(1+i),isa=isa);compare(out)
        print('Idénticos, incluidos nombres y fechas:',isa or 'automático',flush=True)
    run('x',arc,d/'out1',ok=False)
    resumed=run('x',arc,d/'out1','--resume')[-1]
    assert resumed['existing']==len(contents)
    compare(d/'out1')
    run('x',arc,d/'out1','--resume','-f',ok=False)
    run('a',d/'otro.pcs',src,'--resume',ok=False)
    run('a',arc,src,ok=False)
    run('t',arc,'--only','0',ok=False)
    alias=next(x for x in rows if x.get('name')=='copia 1.jpg')
    one=d/'selección';run('x',arc,one,'--only',str(alias['id']+1))
    assert (one/'copia 1.jpg').read_bytes()==contents['copia 1.jpg'] and len(list(one.iterdir()))==1
    run('p',arc,d/'vista.html')
    gallery=(d/'vista.html').read_text(encoding='utf-8')
    assert 'Photo Cold Storage' in gallery and '#3fb8d6' in gallery and 'data:image/png;base64,' in gallery
    thumbs=re.findall(r'data:image/webp;base64,([^"]+)',gallery)
    assert len(thumbs)>=20
    for b in thumbs:
        f=Image.open(io.BytesIO(base64.b64decode(b)))
        f.load();assert f.format=='WEBP' and max(f.size)<=480
    orig=arc.read_bytes()
    bad=d/'dañado.pcs'
    gen=random.Random(42)
    for i in range(30):
        blob=bytearray(orig)
        if i<5:blob=blob[:gen.randrange(len(blob))]
        else:blob[gen.randrange(len(blob))]^=1<<gen.randrange(8)
        bad.write_bytes(blob)
        run('c',bad,ok=False)
    print('Detectados 30 daños y truncamientos',flush=True)
    _,previews,nets,index=stat['parts']
    corrupt=bytearray(orig);corrupt[-48-index-nets-previews//2]^=4;bad.write_bytes(corrupt)
    run('t',bad,ok=False);run('x',bad,d/'recover');compare(d/'recover')
    dst=d/'copias'
    run('recalidad','95',dst,src)
    jpg='día 1/東京/📷_prueba.jpg'
    result=(dst/jpg).read_bytes()
    assert result!=contents[jpg] and metadata(result)==metadata(contents[jpg])
    assert (dst/'progresivo.jpg').read_bytes()==contents['progresivo.jpg']
    assert (dst/'multipagina.jpg').read_bytes()==contents['multipagina.jpg']
    sys.path.insert(0,str(ROOT/'tools'))
    from check_q95 import check_previews,segments
    for name in invalid:
        assert (dst/name).read_bytes()==contents[name],name
    for name,raw in multi.items():
        path=dst/name
        main=src/name
        changed=path.read_bytes()
        assert len(changed)<len(raw)
        assert check_previews(main,path,segments(main),segments(path))==(2 if name=='nikon.jpg' else 1)
        assert Image.open(path).getexif()[274]==6
    print('MPF · dos órdenes de bytes, tres vistas intactas, siete índices y una cola no compatibles',flush=True)
    extra=(dst/extra_key).read_bytes()
    assert len(extra)<len(contents[extra_key]) and extra.endswith(b'prueba de cola')
    assert metadata(extra)==metadata(contents[extra_key])
    assert len(metadata(extra))>=7
    a,b=(Image.open(io.BytesIO(raw)) for raw in (extra,contents[extra_key]))
    a.load(); b.load()
    assert a.size==b.size and a.getexif()[274]==b.getexif()[274]==6
    assert a.info['icc_profile']==b.info['icc_profile'] and len(a.info['icc_profile'])==97000
    print('XMP, ICC en dos fragmentos, APP15, orientación, comentario y cola correctos',flush=True)
    assert (dst/'truncado.jpg').read_bytes()==contents['truncado.jpg']
    assert (dst/jpg).stat().st_mtime_ns==(src/jpg).stat().st_mtime_ns
    run('recalidad','95',dst,src,ok=False)
    reduced=d/'q95.pcs'
    summary=run('a',reduced,'--profile','rapid','--q95','--mini','0','--verify',src)[-1]
    assert summary['converted']>0
    run('p',reduced,d/'missing.html',ok=False)
    run('x',reduced,d/'recoded')
    assert run('comparar',reduced,src)[-1]['identical']==len(contents)
    audit=run('comparar',reduced,d/'recoded',expected=2)
    assert audit[-1]['copies']==summary['converted']
    assert audit[-1]['identical']+audit[-1]['copies']==len(contents)
    changes=[e for e in audit if e.get('event')=='difference']
    assert len(changes)==summary['converted'] and all(e['status']=='copy95' for e in changes)
    print('Comparación con originales y copias al 95 % · correcta',flush=True)
    # El visor pide los bytes verificados sin guardar el JPEG en otra carpeta.
    entries=run('l',reduced)
    photo_id=next(x['id'] for x in entries if x.get('name')==jpg)
    cmd=json.dumps(dict(op='photo',archive=str(reduced),only=[photo_id]))
    p=subprocess.Popen([CLI,'--bridge'],stdin=subprocess.PIPE,stdout=subprocess.PIPE,stderr=subprocess.PIPE)
    p.stdin.write((cmd+'\n').encode());p.stdin.flush()
    timer=threading.Timer(60,p.kill)
    timer.start()
    try:
        messages=[json.loads(line) for line in p.stdout]
        assert p.wait()==0 and messages[-1]['event']=='done'
        restored=b''.join(base64.b64decode(m['jpeg']) for m in messages if m['event']=='slice')
        assert restored==result
    finally:
        timer.cancel()
        if p.poll() is None:p.kill()
    print('Visor de resolución completa · correcto',flush=True)
    for name,b in contents.items():
        assert (src/name).read_bytes()==b
        assert (d/'recoded'/name).read_bytes()==((dst/name).read_bytes() if (dst/name).exists() else b)
    print('Q95 comprobado: EXIF, APP, comentarios, miniatura y fecha',flush=True)
    batch=d/'Lotes de la sesión'
    options=['lotes',batch,src,'--batch','11','--verify','--profile','rapid']
    first=run(*options)
    phases={x.get('phase') for x in first if x['event']=='batch'}
    assert phases=={'create','verify'} and first[-1]['files']==len(contents)
    run(*options,ok=False)
    run(*options,'-f',ok=False)
    run(*options,'--resume','--q95',ok=False)
    resumed=run(*options,'--resume')
    assert resumed[-1]['existing']==len(contents) and resumed[-1]['packed']==first[-1]['packed']
    assert resumed[-1]['parts']==first[-1]['parts']
    assert {x.get('phase') for x in resumed if x['event']=='batch'}=={'sources','verify'}
    parts=sorted(batch.glob('*.pcs'))
    assert len(parts)==(len(contents)+10)//11
    for i,part in enumerate(parts):
        index=run('l',part)[0]
        assert index['part']==i+1 and index['batches']==len(parts)
        run('x',part,d/'por lotes')
    compare(d/'por lotes')
    print('Creación y reanudación por lotes, restauración por separado · correcto',flush=True)
    temp=d/'cancel.pcs'
    p=subprocess.Popen([CLI,'--bridge'],stdin=subprocess.PIPE,stdout=subprocess.PIPE,stderr=subprocess.PIPE)
    payload=json.dumps(dict(op='a',archive=str(temp),inputs=[str(src)]))+'\ncancel\n'
    output,err=p.communicate(payload.encode(),timeout=60)
    assert p.returncode==1 and not temp.exists() and not list(d.glob('.pcs-*.tmp')),(output[-500:],err)
    print('Cancelación limpia · correcto',flush=True)
    # Mantener la entrada abierta mientras se procesa. Al cerrarla se cancela.
    for command in ('resume','cancel'):
        dest=d/(command+'-paused.pcs')
        p=subprocess.Popen([CLI,'--bridge'],stdin=subprocess.PIPE,stdout=subprocess.PIPE,stderr=subprocess.PIPE)
        timer=threading.Timer(55,p.kill)
        timer.start()
        try:
            p.stdin.write((json.dumps(dict(op='a',archive=str(dest),inputs=[str(src)],threads=2))+'\npause\n').encode())
            p.stdin.flush()
            progress=[]
            phases=[]
            for line in p.stdout:
                event=json.loads(line)
                if event['event'] in ('closing','blocks','verify','done'): phases.append(event['event'])
                if event['event']=='progress':
                    progress.append(event['fraction'])
                    if len(progress)==4:
                        assert progress[-1]==progress[-2] and not dest.exists(),progress
                        p.stdin.write((command+'\n').encode())
                        p.stdin.flush()
            assert len(progress)>=4 and p.wait()==int(command=='cancel'),(progress,p.returncode)
            assert dest.exists()==(command=='resume')
            if dest.exists():
                assert phases==['closing','blocks','done'],phases
                run('t',dest)
        finally:
            timer.cancel()
            if p.poll() is None:p.kill()
    print('Pausa, reanudación y cancelación en pausa · correcto',flush=True)

if __name__=='__main__':
    with TemporaryDirectory(prefix='astra-') as td:suite(Path(td))
