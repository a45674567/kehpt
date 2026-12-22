"""Exercise two saved timelines against the native 0.5 manifests."""
from hashlib import sha256
import json
from pathlib import Path
import subprocess
import sys
from tempfile import TemporaryDirectory

import opentimelineio as otio

ROOT = Path(__file__).resolve().parents[1]
E = ROOT/'examples'
TOOLS = ROOT/'tools'
DATA = E/'complete/data'


def require(ok, msg):
    if not ok:
        raise ValueError(msg)


def run(*args):
    result=subprocess.run([sys.executable,'-B',*args],text=True,capture_output=True,timeout=120)
    require(result.returncode==0, result.stderr+result.stdout)
    return result.stdout


def compare_selection(data):
    # This input was pinned by digest before parsing. No files are opened for linking.
    sys.path.insert(0, str(ROOT))
    try:
        from adapters.otio import scan
    finally:
        sys.path.pop(0)
    edit=json.loads(data)
    clip=edit['tracks']['children'][0]['children'][0]
    refs=clip['media_references']
    main=clip['active_media_reference_key']
    refs['OTHER']={**refs[main], 'target_url':'A/C0001.MP4'}
    for key,other in [(main,'OTHER'),('OTHER',main)]:
        clip['active_media_reference_key']=key
        encoded=json.dumps(edit)
        timeline=otio.adapters.read_from_string(encoded,adapter_name='otio_json',
                    media_linker_name=otio.media_linker.MediaLinkingPolicy.DoNotLinkMedia)
        selected=timeline.tracks[0][0].media_reference.target_url
        result=scan(encoded.encode())
        require(selected==refs[key]['target_url'] and not result['issues']
                and result['refs']==[selected,'sound/tone.wav']
                and result.get('alternatives')==[refs[other]['target_url']],
                'OTIO active and inactive targets differ')
    print('PASS both active-key selections agree with OpenTimelineIO')


def verify(tmp):
    for ext in ['otio','mlt']:
        edit='cut.'+ext
        package=E/(ext+'-offline')/'Project.ml'
        raw=package.read_bytes()
        body,mark,seal=raw.rpartition(b'\nseal\t')
        require(body.startswith(b'Open Media List 0.5\n') and mark
                and seal==sha256(body+b'\n').hexdigest().encode('ascii')+b'\n',
                'Invalid native header or manifest seal')
        target=tmp/ext
        result=json.loads(run(TOOLS/'oml.py','recover',package,'--select','data/'+edit,
                              '--store','shelf='+str(DATA),'--out',target))
        stores={entry['path']:entry['store'] for entry in result['verified']}
        require(stores=={'data/'+edit:'package','data/B/C0001.MP4':'shelf',
                         'data/B/C0001.XML':'shelf','data/sound/tone.wav':'shelf'}
                and not result['notChecked'] and not result['unresolved'],
                'Unexpected recovery receipt')
        restored=target/'data'
        actual={p.relative_to(restored).as_posix():p.read_bytes()
                for p in restored.rglob('*') if p.is_file()}
        require(actual=={p:(DATA/p).read_bytes() for p in
                         [edit,'B/C0001.MP4','B/C0001.XML','sound/tone.wav']},'Wrong restored files')
        if ext=='mlt':
            print(run(ROOT/'tests/render_mlt.py',DATA,restored),end='')
            continue
        require(sha256(actual[edit]).hexdigest() ==
                '959b6ba8f20d26202a188a9dc0af4963f349c602d300b66e805f9aaea842d4f8','Unknown edit')
        timeline=otio.adapters.read_from_file(str(restored/edit),
                    media_linker_name=otio.media_linker.MediaLinkingPolicy.DoNotLinkMedia)
        targets={}
        for track in timeline.tracks:
            clip,=track
            targets[track.kind]=clip.media_reference.target_url
            require((clip.duration().value,clip.duration().rate)==(24,24),'Incorrect timing')
        require(len(timeline.tracks)==2 and targets=={'Video':'B/C0001.MP4','Audio':'sound/tone.wav'},
                'Wrong OTIO references')
        require(all((restored/p).is_file() for p in targets.values()),'Missing targets')
        print('PASS OTIO resolved video B and WAV, 24 frames at 24 fps')
        compare_selection(actual[edit])


if __name__=='__main__':
    with TemporaryDirectory() as work:
        verify(Path(work))
