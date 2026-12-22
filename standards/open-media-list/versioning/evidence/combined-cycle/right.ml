Open Media List 0.5
project	urn:uuid:012b5bd4-3dad-4ea1-830f-90b4e14a1c87
name	Two cards, two timelines
description	A one-second edit on card B with separate sound. The same camera filename occurs on both cards.
license	Synthetic test media for interoperability testing. No rights to third-party content are implied.
revision	urn:uuid:5a66876b-4406-5b3b-b20d-ceec88375eb4
parent	urn:uuid:2bf927f4-dc67-439a-aac0-84411d93867f
recovery	Map media to the original authorised data directory. Verify before use.
x-org.example.department	Editorial
published	2026-12-17T01:01:43Z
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
requires	urn:uuid:e07992c0-23ad-404d-826a-1f07fba602d7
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
copy	urn:uuid:54323c6b-0f2c-4563-9a57-e69adbd7685a
file	urn:uuid:d080b0ba-9eee-4e96-951c-75ecca749c55
store	media
key	A/C0001.MP4
end
copy	urn:uuid:175e6d00-010a-4570-b490-2d268f6eca5c
file	urn:uuid:708faa38-597c-4e74-84a5-08898181e9d6
store	media
key	A/C0001.XML
end
copy	urn:uuid:0b69e762-9b6c-4ec2-9d93-e6e59a6d3054
file	urn:uuid:4e00bf59-3596-4705-a3b7-0d7dde88a99a
store	media
key	proxies/A.mp4
end
copy	urn:uuid:dee67770-63ed-4b52-b28a-1c207ab05d81
file	urn:uuid:e07992c0-23ad-404d-826a-1f07fba602d7
store	media
key	B/C0001.MP4
end
copy	urn:uuid:881cb5a3-16b2-4453-8975-9745f884a477
file	urn:uuid:ed99f031-76e3-48ae-8e04-dd2b20197f5b
store	media
key	B/C0001.XML
end
copy	urn:uuid:1f1f27b0-b4e6-4eb1-a8d6-4e756f7f2786
file	urn:uuid:66ab3fdb-3807-4907-ae6a-f718bb73916f
store	media
key	proxies/B.mp4
end
copy	urn:uuid:e08bcc05-0351-449b-a17f-e048dae19231
file	urn:uuid:a2935b5e-492c-4f00-94c5-4f5a8e15cf9e
store	media
key	sound/tone.wav
end
copy	urn:uuid:cd144e27-c30c-4866-9c67-17d2d18a40ca
file	urn:uuid:51614bfc-928a-41ff-9dd2-c9ca874b477e
store	media
key	cut.otio
end
copy	urn:uuid:f100f90e-b510-482e-a3bd-262070c47495
file	urn:uuid:768d86db-ed46-43a9-9cea-efc376557d92
store	media
key	cut.mlt
end
event	urn:uuid:56053079-f9d5-40e3-812a-0928469ac2d5
copy	urn:uuid:54323c6b-0f2c-4563-9a57-e69adbd7685a
at	2026-12-17T01:01:43Z
outcome	verified
agent	Open Media List 0.3 pack
end
event	urn:uuid:a26d90f9-894a-45da-b0c5-e05a310e7ab1
copy	urn:uuid:175e6d00-010a-4570-b490-2d268f6eca5c
at	2026-12-17T01:01:43Z
outcome	verified
agent	Open Media List 0.3 pack
end
event	urn:uuid:82f34db9-3ba9-477c-a1e1-8a1e3bc75a5c
copy	urn:uuid:dee67770-63ed-4b52-b28a-1c207ab05d81
at	2026-12-17T01:01:43Z
outcome	verified
agent	Open Media List 0.3 pack
end
event	urn:uuid:56b71aec-5373-4296-aca6-a479e4ce0a13
copy	urn:uuid:881cb5a3-16b2-4453-8975-9745f884a477
at	2026-12-17T01:01:43Z
outcome	verified
agent	Open Media List 0.3 pack
end
event	urn:uuid:ef699dc2-0dfc-46a1-836e-7ad06569a785
copy	urn:uuid:f100f90e-b510-482e-a3bd-262070c47495
at	2026-12-17T01:01:43Z
outcome	verified
agent	Open Media List 0.3 pack
end
event	urn:uuid:2b94fdde-4efb-4086-b4e5-dece470cbe1f
copy	urn:uuid:cd144e27-c30c-4866-9c67-17d2d18a40ca
at	2026-12-17T01:01:43Z
outcome	verified
agent	Open Media List 0.3 pack
end
event	urn:uuid:d9ac8857-57a1-4e5c-9ac2-7e017123abd5
copy	urn:uuid:0b69e762-9b6c-4ec2-9d93-e6e59a6d3054
at	2026-12-17T01:01:43Z
outcome	verified
agent	Open Media List 0.3 pack
end
event	urn:uuid:1af45c6f-27eb-4ace-905e-b1208260d4d2
copy	urn:uuid:1f1f27b0-b4e6-4eb1-a8d6-4e756f7f2786
at	2026-12-17T01:01:43Z
outcome	verified
agent	Open Media List 0.3 pack
end
event	urn:uuid:d454199c-24e5-4fcf-9f43-25df3ba8cd11
copy	urn:uuid:e08bcc05-0351-449b-a17f-e048dae19231
at	2026-12-17T01:01:43Z
outcome	verified
agent	Open Media List 0.3 pack
end
seal	400171bfd49eca18263b715fc081452dde9126e8610f784e0811a2d1ca7063e3
