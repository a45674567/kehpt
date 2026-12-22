Open Media List 0.5
project	urn:uuid:62b083f6-36f9-4cd7-bcb6-88f5826f6cdc
name	cut.otio
description	Local recovery list for one edit
license	Rights unspecified. Obtain permission from the rights holder.
revision	urn:uuid:e3f20bfa-bd24-4f46-946a-3ec6adf5acb8
parent	urn:uuid:9dc42c77-a13d-4a8d-bafc-a61d94509e3a
recovery	Obtain access separately from the sender. Map shelf to the authorised complete snapshot’s data directory. Verify each copy before use.
published	2026-12-17T01:00:31Z
end
asset	urn:uuid:a9c618ed-305e-4bdb-b82b-13b31cbc2ffb
name	B/C0001.MP4
end
file	urn:uuid:c4af0c79-746b-4963-b833-5a0cd6548d25
asset	urn:uuid:a9c618ed-305e-4bdb-b82b-13b31cbc2ffb
name	C0001.MP4
path	data/B/C0001.MP4
mime	video/mp4
size	12775
sha256	88b4d9fd39b093b4b445c268d37ec3890f3bf15a0e0e4d0d3f3c1a40552c573c
role	original
sha512	452acd65ba238ec0a9b9d985b442c3c3a59d5d14113a4e0ca854a1d5ffaab57a6c61b0b4baf47b11a7d5a8ba7e2a79059306eae3e81e1067a4e796cfeca53776
requires	urn:uuid:2b8c817f-09f6-4e68-b903-e8eae40211d9
end
copy	urn:uuid:391e6f4f-6e96-4083-9051-d975419c18ab
file	urn:uuid:c4af0c79-746b-4963-b833-5a0cd6548d25
store	shelf
key	B/C0001.MP4
end
event	urn:uuid:a76d2738-db53-4138-9ce7-09f8fe72594d
copy	urn:uuid:391e6f4f-6e96-4083-9051-d975419c18ab
at	2026-12-17T00:46:10Z
outcome	verified
agent	OML Node exporter 0.2
end
file	urn:uuid:2b8c817f-09f6-4e68-b903-e8eae40211d9
asset	urn:uuid:a9c618ed-305e-4bdb-b82b-13b31cbc2ffb
name	C0001.XML
path	data/B/C0001.XML
mime	application/xml
size	38
sha256	2ed73aeabe32b5ab573b2015c0d7467ced13ff427514dcda234d78320375acd7
role	sidecar
sha512	898f2f0ea512dad093e51672e91e361a72554b5f151ab3b4a018d82899e4ce79b9209c85f46d5777a35996830d26ffa57b1e819ba271b21636e1b00ea6720694
end
copy	urn:uuid:ca15b2b4-6083-4ed1-ab7b-56ca35ceeae1
file	urn:uuid:2b8c817f-09f6-4e68-b903-e8eae40211d9
store	shelf
key	B/C0001.XML
end
event	urn:uuid:64af920f-8e05-49ab-b3a1-f657b4440d5e
copy	urn:uuid:ca15b2b4-6083-4ed1-ab7b-56ca35ceeae1
at	2026-12-17T00:46:10Z
outcome	verified
agent	OML Node exporter 0.2
end
asset	urn:uuid:2eec6d7d-e36e-439b-9147-42b78a3ccf11
name	cut.otio
end
file	urn:uuid:49159e4c-bae4-4df3-8279-513b9bfcbfe7
asset	urn:uuid:2eec6d7d-e36e-439b-9147-42b78a3ccf11
name	cut.otio
path	data/cut.otio
mime	application/json
size	5374
sha256	959b6ba8f20d26202a188a9dc0af4963f349c602d300b66e805f9aaea842d4f8
role	edit
sha512	1c240571396de1c375242302c3d734b31ec548e7e35c7a4ec9fdcf1bd6e056f73ce4d721c9b95c1363adc3c38b1db36b1996aa1527e18790390e2346b28d6597
coverage	partial
discovery	scan
method	OTIO JSON external references plus required same-stem uppercase XML for video
unresolved	Reference 2 is unavailable
requires	urn:uuid:c4af0c79-746b-4963-b833-5a0cd6548d25
end
copy	urn:uuid:0c3bb10f-d8c1-43ab-bd59-0a817f873462
file	urn:uuid:49159e4c-bae4-4df3-8279-513b9bfcbfe7
store	package
key	data/cut.otio
end
event	urn:uuid:0cde8f1f-eddc-480d-a667-9f3e627163e5
copy	urn:uuid:0c3bb10f-d8c1-43ab-bd59-0a817f873462
at	2026-12-17T01:00:31Z
outcome	verified
agent	OML 0.3 converter
end
seal	663eed57d22f72ed7a2194e5224916778076bfc415b395037372a1df39252b4b
