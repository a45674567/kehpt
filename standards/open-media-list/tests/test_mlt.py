"""Offline regression checks for the conservative, dependency-only MLT scanner."""
from pathlib import Path
import unittest

from adapters.mlt import scan


CUT = (Path(__file__).resolve().parents[1] / "examples/complete/data/cut.mlt").read_bytes()


class MltScanTests(unittest.TestCase):
    def test_bundled_cut(self):
        expected = {"refs": ["B/C0001.MP4", "sound/tone.wav"], "issues": []}
        self.assertEqual(scan(CUT), expected)
        self.assertEqual(scan(b"\xef\xbb\xbf" + CUT), expected)

    def test_flat_single_clip_preserves_resource(self):
        self.assertEqual(scan(b"""
          <mlt producer="output">
            <producer id="item" in="0" out="0">
              <property name="resource">Rushes/Take 2.Mov</property>
              <property name="mlt_service">avformat</property>
            </producer>
            <tractor id="output" in="0" out="0"><track producer="item"/></tractor>
          </mlt>"""), {"refs": ["Rushes/Take 2.Mov"], "issues": []})

    def test_unsupported_graphs(self):
        for before, after in [
            (b'<mlt ', b'<mlt root="SECRET" '),
            (b'<mlt ', b'<mlt xmlns:x="SECRET" '),
            (b'<profile ', b'<profile name="SECRET" '),
            (b'<profile ', b'<playlist/><profile '),
            (b'<profile ', b'<chain/><profile '),
            (b'avformat', b'xml'),
            (b'avformat', b'SECRET'),
            (b'</producer>', b'<filter id="SECRET"/></producer>'),
            (b'</producer>', b'<property name="luma">SECRET</property></producer>'),
            (b'</producer>', b'<property name="resource">other.mov</property></producer>'),
            (b'</producer>', b'<property name="audio_index">2</property></producer>'),
            (b'name="resource"', b'name="resource" src="SECRET"'),
            (b'name="resource"', b'name="warp_resource"'),
            (b'B/C0001.MP4', b'<other/>'),
            (b'B/C0001.MP4', b''),
            (b'</tractor>', b'<transition/></tractor>'),
            (b'producer="cardB"', b'producer="tone"'),
            (b'producer="cardB"', b'producer="absent"'),
            (b'id="tone"', b'id="cardB"'),
            (b'producer="cut"', b'producer="tone"'),
            (b'hide="audio"', b'in="0"'),
            (b'hide="audio"', b'hide="both"'),
            (b'in="0"', b'in="1"'),
            (b'out="23"', b'out="24"'),
            (b'out="23"', b'out="-1"'),
            (b'out="23"', b'out="00:00:01.000"'),
            (b'</mlt>', b'<consumer/></mlt>'),
            (b'</tractor>', b'SECRET</tractor>'),
        ]:
            with self.subTest(before=before, after=after):
                self.assertIn(before, CUT)
                result = scan(CUT.replace(before, after, 1))
                self.assertTrue(result["issues"])
                self.assertNotIn("SECRET", str(result["issues"]))
        for doc in [b'<mlt/>', b'<x/>', b'<mlt><tractor/></mlt>']:
            self.assertTrue(scan(doc)["issues"])

    def test_skips_nonliteral_and_nested_resources(self):
        for resource in [b'edit.mlt', b'other.kdenlive', b'foo.xml', b'cut.otio',
                         b'frame-%04d.mp4', b'*.mov', b'file:///SECRET.wav',
                         b'https://SECRET/movie.mp4', b'clip.mov?key=SECRET',
                         b'/SECRET.wav', b' media.mp4', b'bad\nname.mp4']:
            with self.subTest(resource=resource):
                result = scan(CUT.replace(b'B/C0001.MP4', resource))
                self.assertTrue(result["issues"])
                self.assertNotIn("SECRET", str(result["issues"]))
                self.assertEqual(result["refs"], ["sound/tone.wav"])

    def test_bad_or_blocked_xml(self):
        for data in [b'', b'<mlt>', b'<mlt>\xff</mlt>', CUT.decode().encode("utf-16"),
                     b'<!DOCTYPE mlt SYSTEM "SECRET"><mlt/>',
                     b'<!DOCTYPE mlt [<!ENTITY x "SECRET">]><mlt>&x;</mlt>',
                     b'<mlt><?action SECRET?></mlt>', b'<mlt>&#65;</mlt>',
                     b'<mlt><!--SECRET--></mlt>', b'<mlt><![CDATA[SECRET]]></mlt>',
                     b'<?xml version="1.0" encoding="latin1"?><mlt/>',
                     b' ' * (1024 * 1024) + b'<mlt/>']:
            with self.subTest(prefix=data[:16]):
                with self.assertRaises(ValueError) as err:
                    scan(data)
                self.assertNotIn("SECRET", str(err.exception))
