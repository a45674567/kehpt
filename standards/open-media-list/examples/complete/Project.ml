Open Media List 0.5
project	urn:uuid:012b5bd4-3dad-4ea1-830f-90b4e14a1c87
name	Two cards, two timelines
description	A one-second edit on card B with separate sound. The same camera filename occurs on both cards.
license	Synthetic test media for interoperability testing. No rights to third-party content are implied.
revision	urn:uuid:551b372b-715d-476e-a838-897cc80d950a
parent	urn:uuid:d6b2a31e-db45-4ebf-a4ed-637547b4017a
recovery	All listed files are embedded under data/. Verify their bytes before use. Any additional stores require separate authorisation and mapping.
x-org.example.department	Editorial
published	2026-12-17T01:00:31Z
end
asset	urn:uuid:adc12140-283d-4da8-84ff-f6c942c84751
name	Card A
end
file	urn:uuid:d080b0ba-9eee-4e96-951c-75ecca749c55
asset	urn:uuid:adc12140-283d-4da8-84ff-f6c942c84751
name	C0001.MP4
path	data/A/C0001.MP4
mime	video/mp4
size	40570
sha256	5106227382dbba5ebc125d9e62496d8310b5109e7c8aaf57fbbd383b3d0c54e5
role	original
x-org.example.roll	Camera A
sha512	f0ff39e2a4eb6e18e722acff227ab607d483202f7cd2dd9dbcde3ce681c58f57a0370a2b5e8a4ee9140f804693c8c0ccd3408bfd43b912b7050a375df5cce316
requires	urn:uuid:708faa38-597c-4e74-84a5-08898181e9d6
end
copy	urn:uuid:46be6902-1e91-4651-8212-f53dd44beec0
file	urn:uuid:d080b0ba-9eee-4e96-951c-75ecca749c55
store	shelf
key	A/C0001.MP4
end
event	urn:uuid:2801c176-2243-44d1-a03e-2f4dea70d949
copy	urn:uuid:46be6902-1e91-4651-8212-f53dd44beec0
at	2026-12-17T00:37:07Z
outcome	verified
agent	OML Node exporter 0.1
end
copy	urn:uuid:253e7af7-baa6-4602-8b30-25a3a443fb3a
file	urn:uuid:d080b0ba-9eee-4e96-951c-75ecca749c55
store	package
key	data/A/C0001.MP4
end
file	urn:uuid:708faa38-597c-4e74-84a5-08898181e9d6
asset	urn:uuid:adc12140-283d-4da8-84ff-f6c942c84751
name	C0001.XML
path	data/A/C0001.XML
mime	application/xml
size	38
sha256	5f6475733ec538d4abbc1d0c02bd660bcec706a55fd4ed2155fd35402cc5b187
role	sidecar
sha512	6efde807050e194e21990b93e4641f905bb5cc4b596c044823dbd30c81c05233ac78f2296ab2dae5cb95fec63743da0f3710de699796298327ac4e0ee7add875
end
copy	urn:uuid:61d5b3b1-b494-446a-949c-3275ab69e152
file	urn:uuid:708faa38-597c-4e74-84a5-08898181e9d6
store	shelf
key	A/C0001.XML
end
event	urn:uuid:3ba2e54a-6840-4c9d-aacb-adfc2b34193c
copy	urn:uuid:61d5b3b1-b494-446a-949c-3275ab69e152
at	2026-12-17T00:37:07Z
outcome	verified
agent	OML Node exporter 0.1
end
copy	urn:uuid:29d952a3-efcd-4b54-a676-2a01a7c98134
file	urn:uuid:708faa38-597c-4e74-84a5-08898181e9d6
store	package
key	data/A/C0001.XML
end
file	urn:uuid:4e00bf59-3596-4705-a3b7-0d7dde88a99a
asset	urn:uuid:adc12140-283d-4da8-84ff-f6c942c84751
name	A.mp4
path	data/proxies/A.mp4
mime	video/mp4
size	10211
sha256	25c44f3a0a9c1726e8c0084f4dede5fa3abc4a5402d511ab06ae9fe564c7192f
role	proxy
sha512	8feeba468dda1406280d4f61668d0beba2149a9010678081f2f1436b6af446ef1e7543378b41afa035df53e6b3410757204bac3774ae1b60a21bd9e9414bf768
derivedFrom	urn:uuid:d080b0ba-9eee-4e96-951c-75ecca749c55
end
copy	urn:uuid:e4b0e694-9ece-47c1-8f0d-f062c5ef5868
file	urn:uuid:4e00bf59-3596-4705-a3b7-0d7dde88a99a
store	package
key	data/proxies/A.mp4
end
asset	urn:uuid:41319d68-f8e1-4b07-9e37-f33795c406a9
name	Card B
end
file	urn:uuid:e07992c0-23ad-404d-826a-1f07fba602d7
asset	urn:uuid:41319d68-f8e1-4b07-9e37-f33795c406a9
name	C0001.MP4
path	data/B/C0001.MP4
mime	video/mp4
size	12775
sha256	88b4d9fd39b093b4b445c268d37ec3890f3bf15a0e0e4d0d3f3c1a40552c573c
role	original
x-org.example.roll	Camera B
sha512	452acd65ba238ec0a9b9d985b442c3c3a59d5d14113a4e0ca854a1d5ffaab57a6c61b0b4baf47b11a7d5a8ba7e2a79059306eae3e81e1067a4e796cfeca53776
requires	urn:uuid:ed99f031-76e3-48ae-8e04-dd2b20197f5b
end
copy	urn:uuid:a6a38314-5c4b-4023-af35-de3d7858f012
file	urn:uuid:e07992c0-23ad-404d-826a-1f07fba602d7
store	shelf
key	B/C0001.MP4
end
event	urn:uuid:eb91a080-cd6e-4437-9714-a546f3a411e1
copy	urn:uuid:a6a38314-5c4b-4023-af35-de3d7858f012
at	2026-12-17T00:37:07Z
outcome	verified
agent	OML Node exporter 0.1
end
copy	urn:uuid:82689636-f35e-4835-b2ba-85b4ac1a5c18
file	urn:uuid:e07992c0-23ad-404d-826a-1f07fba602d7
store	package
key	data/B/C0001.MP4
end
file	urn:uuid:ed99f031-76e3-48ae-8e04-dd2b20197f5b
asset	urn:uuid:41319d68-f8e1-4b07-9e37-f33795c406a9
name	C0001.XML
path	data/B/C0001.XML
mime	application/xml
size	38
sha256	2ed73aeabe32b5ab573b2015c0d7467ced13ff427514dcda234d78320375acd7
role	sidecar
sha512	898f2f0ea512dad093e51672e91e361a72554b5f151ab3b4a018d82899e4ce79b9209c85f46d5777a35996830d26ffa57b1e819ba271b21636e1b00ea6720694
end
copy	urn:uuid:8f112cb6-4253-4587-9aa2-2e6b8513eea8
file	urn:uuid:ed99f031-76e3-48ae-8e04-dd2b20197f5b
store	shelf
key	B/C0001.XML
end
event	urn:uuid:b204b467-905a-4abd-a4c3-cf293d26a08d
copy	urn:uuid:8f112cb6-4253-4587-9aa2-2e6b8513eea8
at	2026-12-17T00:37:07Z
outcome	verified
agent	OML Node exporter 0.1
end
copy	urn:uuid:0618cca1-7849-489f-90a4-718f17501772
file	urn:uuid:ed99f031-76e3-48ae-8e04-dd2b20197f5b
store	package
key	data/B/C0001.XML
end
file	urn:uuid:66ab3fdb-3807-4907-ae6a-f718bb73916f
asset	urn:uuid:41319d68-f8e1-4b07-9e37-f33795c406a9
name	B.mp4
path	data/proxies/B.mp4
mime	video/mp4
size	2844
sha256	c9244bb280f1ba88337d7c9579f56204cd847d1b97e5d8d5dd673b04bc33c359
role	proxy
sha512	63f531e7e6839e938d84b268c9465ecbd174085a13a6ef15e406fc893dec2811d471b49a1afdb3c4c9a142fdc49d4f359c634d37baa69c551b124843fed04929
derivedFrom	urn:uuid:e07992c0-23ad-404d-826a-1f07fba602d7
end
copy	urn:uuid:c24c0f3e-4a31-4ebd-9528-be665f74ee65
file	urn:uuid:66ab3fdb-3807-4907-ae6a-f718bb73916f
store	package
key	data/proxies/B.mp4
end
asset	urn:uuid:c7185370-195f-4652-9255-4dc1cd039e09
name	Separate sound
end
file	urn:uuid:a2935b5e-492c-4f00-94c5-4f5a8e15cf9e
asset	urn:uuid:c7185370-195f-4652-9255-4dc1cd039e09
name	tone.wav
path	data/sound/tone.wav
mime	audio/wav
size	96078
sha256	29064efa631f7dcaa1e429ecb662939c8528d85e5c066205b80bcf021e393adc
role	original
sha512	83807ffa93d70f2c236c36dff99a0ae723f68c7038929caa4acddb8f621d64cf8532a8b5ca0dc9a2615b5f14bf8ec086a34212326d5e0e2a880b207bf716cc06
end
copy	urn:uuid:a6535a5d-cbad-4d1b-aa7b-27117ac757ea
file	urn:uuid:a2935b5e-492c-4f00-94c5-4f5a8e15cf9e
store	shelf
key	sound/tone.wav
end
event	urn:uuid:66e712a0-f33b-4020-b867-6f8a6a716d30
copy	urn:uuid:a6535a5d-cbad-4d1b-aa7b-27117ac757ea
at	2026-12-17T00:37:07Z
outcome	verified
agent	OML Node exporter 0.1
end
copy	urn:uuid:f8cc7522-a870-4de7-8260-d4b094b2ea95
file	urn:uuid:a2935b5e-492c-4f00-94c5-4f5a8e15cf9e
store	package
key	data/sound/tone.wav
end
asset	urn:uuid:815dc858-5cd2-4efe-84b3-1b6078681ccb
name	Card B edit in OTIO
end
file	urn:uuid:51614bfc-928a-41ff-9dd2-c9ca874b477e
asset	urn:uuid:815dc858-5cd2-4efe-84b3-1b6078681ccb
name	cut.otio
path	data/cut.otio
mime	application/json
size	5374
sha256	959b6ba8f20d26202a188a9dc0af4963f349c602d300b66e805f9aaea842d4f8
role	edit
sha512	1c240571396de1c375242302c3d734b31ec548e7e35c7a4ec9fdcf1bd6e056f73ce4d721c9b95c1363adc3c38b1db36b1996aa1527e18790390e2346b28d6597
coverage	complete
discovery	unspecified
requires	urn:uuid:e07992c0-23ad-404d-826a-1f07fba602d7
requires	urn:uuid:a2935b5e-492c-4f00-94c5-4f5a8e15cf9e
end
copy	urn:uuid:96dce2e0-d4ad-4515-8fb9-e0ca3f5b4165
file	urn:uuid:51614bfc-928a-41ff-9dd2-c9ca874b477e
store	package
key	data/cut.otio
end
asset	urn:uuid:16665ac3-ac14-4245-a651-6b4ddb2cde3c
name	Card B edit in MLT
end
file	urn:uuid:768d86db-ed46-43a9-9cea-efc376557d92
asset	urn:uuid:16665ac3-ac14-4245-a651-6b4ddb2cde3c
name	cut.mlt
path	data/cut.mlt
mime	application/xml
size	852
sha256	32c4041adf29e3d118066c7bab0716b0f5dd4762e483ceaba030dca48c6e71f0
role	edit
sha512	a3e039a150447dc3c18ceb18490cb56b4c2fcf6761e87b571615bc04ea641452be925d9b02a4eab4c28287614030d7f3bdb500d3f89ebffc9bff641dcc1882a2
coverage	complete
discovery	unspecified
requires	urn:uuid:e07992c0-23ad-404d-826a-1f07fba602d7
requires	urn:uuid:a2935b5e-492c-4f00-94c5-4f5a8e15cf9e
end
copy	urn:uuid:be712c87-e2ff-415f-83dc-1bb7fbcd7844
file	urn:uuid:768d86db-ed46-43a9-9cea-efc376557d92
store	package
key	data/cut.mlt
end
event	urn:uuid:ea2a807c-1b55-4fa2-9320-10315b63c4a3
copy	urn:uuid:253e7af7-baa6-4602-8b30-25a3a443fb3a
at	2026-12-17T01:00:31Z
outcome	verified
agent	OML 0.3 converter
end
event	urn:uuid:ebc0755c-98a2-4859-9d68-7a0b658d0dc1
copy	urn:uuid:29d952a3-efcd-4b54-a676-2a01a7c98134
at	2026-12-17T01:00:31Z
outcome	verified
agent	OML 0.3 converter
end
event	urn:uuid:9758ef41-af1e-471e-8508-7fde52486583
copy	urn:uuid:82689636-f35e-4835-b2ba-85b4ac1a5c18
at	2026-12-17T01:00:31Z
outcome	verified
agent	OML 0.3 converter
end
event	urn:uuid:5359617c-d8d3-4d0e-8f17-20f21c4bc689
copy	urn:uuid:0618cca1-7849-489f-90a4-718f17501772
at	2026-12-17T01:00:31Z
outcome	verified
agent	OML 0.3 converter
end
event	urn:uuid:06216486-bf94-420e-b97c-b93c639f0ce2
copy	urn:uuid:be712c87-e2ff-415f-83dc-1bb7fbcd7844
at	2026-12-17T01:00:31Z
outcome	verified
agent	OML 0.3 converter
end
event	urn:uuid:7412eb0c-77d8-477f-97d4-ff68976279ca
copy	urn:uuid:96dce2e0-d4ad-4515-8fb9-e0ca3f5b4165
at	2026-12-17T01:00:31Z
outcome	verified
agent	OML 0.3 converter
end
event	urn:uuid:ab63662a-b1a4-4c5f-ac0a-fa778c2ef8c0
copy	urn:uuid:e4b0e694-9ece-47c1-8f0d-f062c5ef5868
at	2026-12-17T01:00:31Z
outcome	verified
agent	OML 0.3 converter
end
event	urn:uuid:b8e18978-051b-4b98-8fc8-4953e3f6d30d
copy	urn:uuid:c24c0f3e-4a31-4ebd-9528-be665f74ee65
at	2026-12-17T01:00:31Z
outcome	verified
agent	OML 0.3 converter
end
event	urn:uuid:5f14f983-0a42-4f8b-a1d4-cfc8f0c4508e
copy	urn:uuid:f8cc7522-a870-4de7-8260-d4b094b2ea95
at	2026-12-17T01:00:31Z
outcome	verified
agent	OML 0.3 converter
end
seal	ae682f2defcc9f0f418fc88b97db6d878f33b94f19838ca3cb2cbc52d3bba1b9
